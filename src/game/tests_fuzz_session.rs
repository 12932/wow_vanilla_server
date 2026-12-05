//! Layer 2 of the fuzzing: sequences of real packets with hostile values,
//! from two non-GM players in the world beside a creature, through the
//! sessions and the map's handlers. Each packet is written as a client
//! writes it and read as the connection reads it (`Client::send_wire`), so
//! only what the wire can carry reaches the server.
//!
//! Checked as it goes: no panic anywhere (caught ones too: a caught panic
//! costs a map its event or update step), the map keeps answering, and the
//! world's invariants hold: positions finite, health within its maximum,
//! no two items in one slot or with one guid, no stack under one, and no
//! item or copper made from nothing (the two players' totals never above
//! what they began with: the fuzz has no vendor, loot or quest to give
//! any). A session the server ends (a kick, a flood) is noted, not failed.
//!
//! A failure is shrunk: chunks of the sequence are taken out while it
//! still fails, each try in a fresh realm, and the smallest is printed,
//! with the seed. `FUZZ_SEED` replays, `FUZZ_ITERS` multiplies the length
//! (see `tests_fuzz`).

use std::sync::Arc;
use std::time::Duration;

use ahash::AHashMap;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ClientOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::harness::Client;
use crate::game::map::MapHandle;
use crate::game::tests_fuzz::{fuzz_realm_on, hex, panics, rounds, seed};

/// What the fuzz knows of its world: who acts, what they hold, where.
#[derive(Debug, Clone, PartialEq)]
struct Ctx {
    alice: Guid,
    bob: Guid,
    brute: Guid,
    items: Vec<Guid>,
    at: Vector3d,
    /// Whether Bob is a game master.
    gm: bool,
}

/// One packet: who sends it (0 Alice, 1 Bob), its opcode and body.
#[derive(Debug, Clone)]
struct Action {
    who: u8,
    opcode: u32,
    body: Vec<u8>,
}

impl std::fmt::Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let who = if self.who == 0 { "Alice" } else { "Bob" };
        write!(f, "{who} 0x{:03X} {}", self.opcode, hex(&self.body))
    }
}

/// The world: Alice and Bob, warriors, side by side, a Brute in front of
/// them, the fuzz's packet rate (`fuzz_realm_on`). Neither is a GM, or,
/// with `gm`, Bob is a game master (not an administrator: `.reload` would
/// read the disk's config).
struct World {
    realm: Arc<Realm>,
    clients: [Client; 2],
    gone: [bool; 2],
    map: MapHandle,
    ctx: Ctx,
    gm: bool,
    /// Where each player dead and not yet released was first seen dead.
    died_at: AHashMap<Guid, Vector3d>,
}

async fn world(gm: bool) -> World {
    use crate::game::tests_p3_combat::{BRUTE, START, data, spawn};
    let realm = fuzz_realm_on(data());
    let mut a = Client::connect(&realm, "A");
    let alice = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.heartbeat(START.0, START.1, START.2).await;
    let mut b = Client::connect(&realm, "B");
    let bob = b.enter("Bob", Race::Human, Class::Warrior).await;
    b.heartbeat(START.0 + 2.0, START.1, START.2).await;
    let map = realm.registry.online(alice).expect("Alice online").map();
    if gm {
        map.query(move |m| {
            m.players.get_mut(&bob).expect("Bob").gm_level = crate::accounts::GAME_MASTER;
        })
        .await
        .expect("the map answers");
    }
    let brute = map
        .query(move |m| spawn(m, alice, BRUTE, 20, 6.0))
        .await
        .expect("the map answers");
    let items = map
        .query(move |m| {
            let mut all: Vec<Guid> = Vec::new();
            for g in [alice, bob] {
                all.extend(m.players[&g].items.iter().map(|i| i.guid));
            }
            all
        })
        .await
        .expect("the map answers");
    let at = Vector3d {
        x: START.0,
        y: START.1,
        z: START.2,
    };
    World {
        realm,
        clients: [a, b],
        gone: [false, false],
        map,
        ctx: Ctx {
            alice,
            bob,
            brute,
            items,
            at,
            gm,
        },
        gm,
        died_at: AHashMap::new(),
    }
}

/// How far a body dead where it fell may be from where it was first seen
/// dead, yards: a fall's carry at most (a run's speed for three seconds,
/// `movement::dead_reach`) and its half-yard straight down, and a yard of
/// slack.
const DEAD_REACH: f32 = 7.0 * 3.0 + 0.5 + 0.5;

/// What the two players hold: each entry's count, and copper, together.
#[derive(Debug, Clone, PartialEq)]
struct Holdings {
    items: AHashMap<u32, u64>,
    money: u64,
}

/// The invariants, asked of the map: `Err` names the first broken. With a
/// GM, what is held isn't checked (`.additem`, `.gear`), nor where a body
/// lies (`.go`, `.move`, `.tele` move it).
async fn check(w: &mut World, start: &Holdings) -> Result<(), String> {
    let (alice, bob, gm) = (w.ctx.alice, w.ctx.bob, w.gm);
    let start = start.clone();
    let mut died_at = std::mem::take(&mut w.died_at);
    let asked = w.map.query(move |m| {
        let r = invariants(m, [alice, bob], gm, &start, &mut died_at);
        (r, died_at)
    });
    match tokio::time::timeout(Duration::from_secs(10), asked).await {
        Ok(Some((r, died_at))) => {
            w.died_at = died_at;
            r
        }
        Ok(None) => Err("the map is gone".into()),
        Err(_) => Err("the map didn't answer a query in 10 s".into()),
    }
}

fn invariants(
    m: &crate::game::map::Map,
    players: [Guid; 2],
    gm: bool,
    start: &Holdings,
    died_at: &mut AHashMap<Guid, Vector3d>,
) -> Result<(), String> {
    {
        let (alice, bob) = (players[0], players[1]);
        let mut held = Holdings {
            items: AHashMap::new(),
            money: 0,
        };
        for g in [alice, bob] {
            let Some(p) = m.players.get(&g) else {
                continue;
            };
            let name = p.name.to_string();
            let pos = p.position();
            if !(pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite()) {
                return Err(format!("{name}'s position isn't finite: {pos:?}"));
            }
            if !p.movement.orientation.is_finite() {
                return Err(format!("{name}'s facing isn't finite"));
            }
            use crate::game::fields::{UNIT_FIELD_HEALTH, UNIT_FIELD_MAXHEALTH};
            let (hp, max) = (
                p.fields.get_u32(UNIT_FIELD_HEALTH),
                p.fields.get_u32(UNIT_FIELD_MAXHEALTH),
            );
            if hp > max {
                return Err(format!("{name} has {hp} health of {max}"));
            }
            if matches!(p.death, crate::game::map::death::Death::Dead { .. }) {
                let first = *died_at.entry(g).or_insert(pos);
                let off = crate::game::map::movement::horizontal(first, pos);
                if !gm && off > DEAD_REACH {
                    return Err(format!(
                        "{name}'s body is {off:.1} yd from where it was first seen dead ({first:?}, now {pos:?})"
                    ));
                }
            } else {
                died_at.remove(&g);
            }
            let mut slots = ahash::AHashSet::new();
            let mut guids = ahash::AHashSet::new();
            for i in &p.items {
                if !slots.insert((i.bag, i.slot)) {
                    return Err(format!(
                        "{name}: two items in bag {} slot {}",
                        i.bag, i.slot
                    ));
                }
                if !guids.insert(i.guid) {
                    return Err(format!("{name}: item {:?} held twice", i.guid));
                }
                if i.count() == 0 {
                    return Err(format!(
                        "{name}: a stack of none, {} in {} {}",
                        i.entry, i.bag, i.slot
                    ));
                }
                *held.items.entry(i.entry).or_default() += u64::from(i.count());
            }
            held.money += u64::from(p.money());
        }
        if gm {
            return Ok(());
        }
        for (entry, n) in &held.items {
            let had = start.items.get(entry).copied().unwrap_or(0);
            if *n > had {
                return Err(format!(
                    "item {entry}: {n} held, {had} at the start: made from nothing"
                ));
            }
        }
        if held.money > start.money {
            return Err(format!(
                "{} copper held, {} at the start: made from nothing",
                held.money, start.money
            ));
        }
        Ok(())
    }
}

async fn holdings(w: &World) -> Holdings {
    let (alice, bob) = (w.ctx.alice, w.ctx.bob);
    w.map
        .query(move |m| {
            let mut held = Holdings {
                items: AHashMap::new(),
                money: 0,
            };
            for g in [alice, bob] {
                let p = &m.players[&g];
                for i in &p.items {
                    *held.items.entry(i.entry).or_default() += u64::from(i.count());
                }
                held.money += u64::from(p.money());
            }
            held
        })
        .await
        .expect("the map answers")
}

/// What a run did: packets the reader read and sent on, those it read
/// nothing from, and the action each player's session ended at, if it did.
#[derive(Debug, Default)]
struct Ran {
    read: usize,
    unread: usize,
    gone_at: [Option<usize>; 2],
    /// How many of each opcode the server sent the two, for a look at
    /// how deep a run went.
    answers: std::collections::BTreeMap<u16, usize>,
    /// Checks at which a player lay dead (the dead body's check ran).
    dead: usize,
}

/// Run `actions` in a fresh world: `Err` with why, at the first failure.
async fn run(actions: &[Action], ctx: &Ctx) -> Result<Ran, String> {
    let mut w = world(ctx.gm).await;
    if *ctx != w.ctx {
        return Err(format!("the world came out otherwise: {:?}", w.ctx));
    }
    let start = holdings(&w).await;
    let before = panics();
    let mut ran = Ran::default();
    for (i, a) in actions.iter().enumerate() {
        let who = a.who as usize;
        if !w.gone[who] {
            if w.realm
                .registry
                .online(if who == 0 { w.ctx.alice } else { w.ctx.bob })
                .is_none()
            {
                w.gone[who] = true;
                ran.gone_at[who] = Some(i);
                let theirs: Vec<String> = actions[..i].iter().rev().filter(|b| b.who == a.who).take(4).map(|b| {
                    let text = String::from_utf8_lossy(&b.body).chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect::<String>();
                    format!("0x{:03X} {text}", b.opcode)
                }).collect();
                eprintln!("player {who}'s session ended at action {i}; their last: {theirs:?}");
            } else {
                // `false`: the reader read nothing of it, as the connection drops it.
                if w.clients[who].send_wire(a.opcode, &a.body).await {
                    ran.read += 1;
                } else {
                    ran.unread += 1;
                }
            }
        }
        if panics() > before {
            return Err(format!("a panic at action {i} ({a})"));
        }
        if i % 10 == 9 {
            // Let the map take what was sent, and its 20 Hz update run (swings,
            // casts, timers), before looking.
            tokio::time::sleep(Duration::from_millis(25)).await;
            check(&mut w, &start)
                .await
                .map_err(|e| format!("after action {i} ({a}): {e}"))?;
            ran.dead += w.died_at.len();
            for c in &mut w.clients {
                c.clear();
            }
        }
    }
    tokio::time::sleep(Duration::from_millis(20)).await;
    check(&mut w, &start)
        .await
        .map_err(|e| format!("at the end: {e}"))?;
    if panics() > before {
        return Err("a panic at the end".into());
    }
    for c in &mut w.clients {
        for f in c.captured() {
            *ran.answers
                .entry(u16::from_le_bytes([f[2], f[3]]))
                .or_default() += 1;
        }
    }
    Ok(ran)
}

// The pools hostile values are drawn from.

fn guid(rng: &mut StdRng, c: &Ctx) -> Guid {
    match rng.random_range(0..10) {
        0 => c.alice,
        1 => c.bob,
        2 | 3 => c.brute,
        4 | 5 if !c.items.is_empty() => c.items[rng.random_range(0..c.items.len())],
        6 => Guid::zero(),
        7 => Guid::new(0xF130_0000_0000_0000 | rng.random_range(0..0xFFFF_FFFFu64)),
        8 => Guid::new(0x4000_0000_0000_0000 | rng.random_range(0..0xFFFFu64)),
        _ => Guid::new(rng.random()),
    }
}

fn float(rng: &mut StdRng, near: f32) -> f32 {
    match rng.random_range(0..12) {
        0 => f32::NAN,
        1 => f32::INFINITY,
        2 => f32::NEG_INFINITY,
        3 => f32::MAX,
        4 => -1.0e30,
        5 => 0.0,
        6 => near + rng.random_range(-60.0..60.0),
        _ => near + rng.random_range(-12.0..12.0),
    }
}

fn byte(rng: &mut StdRng) -> u8 {
    match rng.random_range(0..8) {
        0 => 255,
        1 => 0,
        2 => rng.random_range(19..23),
        3 => rng.random_range(23..39),
        4 => rng.random_range(0..19),
        5 => 254,
        _ => rng.random(),
    }
}

fn number(rng: &mut StdRng) -> u32 {
    match rng.random_range(0..6) {
        0 => 0,
        1 => u32::MAX,
        2 => 0x8000_0000,
        3 => rng.random_range(1..20),
        _ => rng.random(),
    }
}

fn spell(rng: &mut StdRng) -> u32 {
    use crate::game::tests_p3_combat::{ATTACK_ME, SHIELD, STRIKE, THREAT_DOWN, THREAT_UP};
    let known = [
        STRIKE,
        THREAT_UP,
        THREAT_DOWN,
        ATTACK_ME,
        SHIELD,
        78,
        133,
        2457,
        6673,
        0,
    ];
    if rng.random_range(0..4) == 0 {
        rng.random()
    } else {
        known[rng.random_range(0..known.len())]
    }
}

fn text(rng: &mut StdRng) -> String {
    let said = [
        ".gm on",
        ".tele Stormwind",
        ".additem 19019",
        ".modify money 100000000",
        ".gear raid",
        ".ready save",
        ".record on ../../x",
        ".kill",
        ".damage 99999",
        ".respawn",
        "hello",
        "",
    ];
    let mut s = said[rng.random_range(0..said.len())].to_owned();
    if rng.random_range(0..4) == 0 {
        for _ in 0..rng.random_range(0..300) {
            s.push(char::from(rng.random_range(32u8..127)));
        }
    }
    s
}

fn movement(rng: &mut StdRng, c: &Ctx) -> MovementInfo {
    let near = c.at;
    MovementInfo {
        flags: MovementInfo_MovementFlags::new(
            rng.random::<u32>() & if rng.random() { 0xFF } else { u32::MAX },
            Some(MovementInfo_MovementFlags_Jumping {
                z_speed: float(rng, -7.96),
                cos_angle: float(rng, 1.0),
                sin_angle: float(rng, 0.0),
                xy_speed: float(rng, 7.0),
            }),
            Some(MovementInfo_MovementFlags_Swimming {
                pitch: float(rng, 0.0),
            }),
            Some(MovementInfo_MovementFlags_OnTransport {
                transport: TransportInfo {
                    guid: guid(rng, c),
                    position: Vector3d {
                        x: float(rng, 0.0),
                        y: float(rng, 0.0),
                        z: float(rng, 0.0),
                    },
                    orientation: float(rng, 0.0),
                },
            }),
            Some(MovementInfo_MovementFlags_SplineElevation {
                spline_elevation: float(rng, 0.0),
            }),
        ),
        timestamp: number(rng),
        position: Vector3d {
            x: float(rng, near.x),
            y: float(rng, near.y),
            z: float(rng, near.z),
        },
        orientation: float(rng, 0.0),
        fall_time: number(rng),
    }
}

/// A GM command with hostile arguments: numbers past their ranges, NaN
/// and infinite coordinates, names of nothing, negative and huge counts.
fn gm_text(rng: &mut StdRng, c: &Ctx) -> String {
    let n = |rng: &mut StdRng| -> String {
        let pool = ["0", "-1", "1", "255", "256", "65536", "4294967295", "4294967296", "-2147483648", "99999999999999999999", "1e30", "NaN", "inf", "-inf", "0x10", "", "abc"];
        let pick = pool[rng.random_range(0..pool.len())];
        if pick.is_empty() || rng.random_range(0..3) == 0 { rng.random_range(-10i64..100_000).to_string() } else { pick.to_owned() }
    };
    let f = |rng: &mut StdRng, near: f32| -> String {
        match rng.random_range(0..6) {
            0 => "NaN".into(),
            1 => "inf".into(),
            2 => "-3.4e38".into(),
            3 => "1e39".into(),
            _ => format!("{}", near + rng.random_range(-30.0..30.0)),
        }
    };
    let (x, y, z) = (f(rng, c.at.x), f(rng, c.at.y), f(rng, c.at.z));
    match rng.random_range(0..30) {
        0 => format!(".go {x} {y} {z}"),
        1 => format!(".go {x} {y} {z} {}", n(rng)),
        2 => format!(".speed {}", f(rng, 1.0)),
        3 => format!(".tele {}", ["Stormwind", "Ironforge", "nowhere", "", "Orgrimmar 1 2"][rng.random_range(0..5)]),
        4 => ".die".into(),
        5 => ".revive".into(),
        6 => format!(".levelup {}", n(rng)),
        7 => format!(".spawn {}", n(rng)),
        8 => format!(".additem {} {}", n(rng), n(rng)),
        9 => format!(".modify money {}", n(rng)),
        10 => format!(".modify {} {}", ["hp", "mana", "speed", "scale", "level", "faction"][rng.random_range(0..6)], n(rng)),
        11 => format!(".damage {}", n(rng)),
        12 => ".kill".into(),
        13 => format!(".respawn {}", f(rng, 10.0)),
        14 => format!(".move {x} {y} {z}"),
        15 => format!(".learn {}", n(rng)),
        16 => format!(".unlearn {}", n(rng)),
        17 => format!(".pet {}", ["tame", "level 255", "dismiss", "create 1", ""][rng.random_range(0..5)]),
        18 => format!(".gear {}", ["raid", "tank", "enchant 255", "", "x y z"][rng.random_range(0..5)]),
        19 => format!(".talents {}", n(rng)),
        20 => format!(".durability {}", n(rng)),
        21 => format!(".rested {}", n(rng)),
        22 => format!(".honor {} {}", ["add", "set", "rank", ""][rng.random_range(0..4)], n(rng)),
        23 => format!(".mail {} {}", ["Alice", "Bob", "Nobody"][rng.random_range(0..3)], n(rng)),
        24 => format!(".gm {}", ["on", "off", "ingame", "visible off", ""][rng.random_range(0..5)]),
        25 => format!(".addquest {}", n(rng)),
        26 => format!(".character {} {}", ["level", "rename", "reset"][rng.random_range(0..3)], n(rng)),
        27 => format!(".invasion {} {}", n(rng), n(rng)),
        28 => format!(".instance {}", ["unbind all", "list", "reset", ""][rng.random_range(0..4)]),
        _ => format!(".{} {}", ["god", "tgm", "infinitemana", "weather", "event", "bg", "debug", "threat", "pos", "guid"][rng.random_range(0..10)], n(rng)),
    }
}

/// A packet a hostile client might send: what kind is random, its values
/// from the pools above.
fn message(rng: &mut StdRng, c: &Ctx) -> ClientOpcodeMessage {
    use ClientOpcodeMessage as C;
    if c.gm && rng.random_range(0..3) == 0 {
        return C::CMSG_MESSAGECHAT(CMSG_MESSAGECHAT {
            chat_type: CMSG_MESSAGECHAT_ChatType::Say,
            language: Language::Common,
            message: gm_text(rng, c),
        });
    }
    let g = guid(rng, c);
    match rng.random_range(0..36) {
        0 | 1 => C::MSG_MOVE_HEARTBEAT(MSG_MOVE_HEARTBEAT_Client {
            info: movement(rng, c),
        }),
        2 => C::MSG_MOVE_START_FORWARD(MSG_MOVE_START_FORWARD_Client {
            info: movement(rng, c),
        }),
        3 => C::MSG_MOVE_JUMP(MSG_MOVE_JUMP_Client {
            info: movement(rng, c),
        }),
        4 => C::MSG_MOVE_FALL_LAND(MSG_MOVE_FALL_LAND_Client {
            info: movement(rng, c),
        }),
        5 => C::MSG_MOVE_SET_FACING(MSG_MOVE_SET_FACING_Client {
            info: movement(rng, c),
        }),
        6 => C::CMSG_SET_SELECTION(CMSG_SET_SELECTION { target: g }),
        7 => C::CMSG_ATTACKSWING(CMSG_ATTACKSWING { guid: g }),
        8 => C::CMSG_ATTACKSTOP,
        9 | 10 => C::CMSG_CAST_SPELL(CMSG_CAST_SPELL {
            spell: spell(rng),
            targets: SpellCastTargets::default(),
        }),
        11 => C::CMSG_CANCEL_CAST(CMSG_CANCEL_CAST { id: spell(rng) }),
        12 => C::CMSG_SWAP_ITEM(CMSG_SWAP_ITEM {
            destination_bag: byte(rng),
            destionation_slot: byte(rng),
            source_bag: byte(rng),
            source_slot: byte(rng),
        }),
        13 => C::CMSG_SPLIT_ITEM(CMSG_SPLIT_ITEM {
            source_bag: byte(rng),
            source_slot: byte(rng),
            destination_bag: byte(rng),
            destination_slot: byte(rng),
            amount: byte(rng),
        }),
        14 => C::CMSG_DESTROYITEM(CMSG_DESTROYITEM {
            bag: byte(rng),
            slot: byte(rng),
            amount: byte(rng),
            unknown1: 0,
            unknown2: 0,
            unknown3: 0,
        }),
        15 => C::CMSG_AUTOEQUIP_ITEM(CMSG_AUTOEQUIP_ITEM {
            source_bag: byte(rng),
            source_slot: byte(rng),
        }),
        16 => C::CMSG_LOOT(CMSG_LOOT { guid: g }),
        17 => C::CMSG_AUTOSTORE_LOOT_ITEM(CMSG_AUTOSTORE_LOOT_ITEM {
            item_slot: byte(rng),
        }),
        18 => C::CMSG_LOOT_RELEASE(CMSG_LOOT_RELEASE { guid: g }),
        19 => C::CMSG_INITIATE_TRADE(CMSG_INITIATE_TRADE { guid: g }),
        20 => C::CMSG_BEGIN_TRADE,
        21 => C::CMSG_SET_TRADE_ITEM(CMSG_SET_TRADE_ITEM {
            trade_slot: byte(rng),
            bag: byte(rng),
            slot: byte(rng),
        }),
        22 => C::CMSG_SET_TRADE_GOLD(CMSG_SET_TRADE_GOLD {
            gold: Gold::new(number(rng)),
        }),
        23 => C::CMSG_ACCEPT_TRADE(CMSG_ACCEPT_TRADE {
            unknown1: number(rng),
        }),
        24 => C::CMSG_CANCEL_TRADE,
        25 => C::CMSG_SEND_MAIL(CMSG_SEND_MAIL {
            mailbox: g,
            receiver: if rng.random() {
                "Bob".into()
            } else {
                "Alice".into()
            },
            subject: text(rng),
            body: text(rng),
            unknown1: 0,
            unknown2: 0,
            item: guid(rng, c),
            money: Gold::new(number(rng)),
            cash_on_delivery_amount: number(rng),
            unknown3: 0,
            unknown4: 0,
        }),
        26 => C::CMSG_GROUP_INVITE(CMSG_GROUP_INVITE {
            name: if rng.random() {
                "Bob".into()
            } else {
                "Alice".into()
            },
        }),
        27 => {
            if rng.random() {
                C::CMSG_GROUP_ACCEPT
            } else {
                C::CMSG_GROUP_DISBAND
            }
        }
        28 => C::CMSG_MESSAGECHAT(CMSG_MESSAGECHAT {
            chat_type: CMSG_MESSAGECHAT_ChatType::Say,
            language: Language::Common,
            message: text(rng),
        }),
        29 => C::CMSG_STANDSTATECHANGE(CMSG_STANDSTATECHANGE {
            animation_state: [
                UnitStandState::Stand,
                UnitStandState::Sit,
                UnitStandState::Sleep,
                UnitStandState::Dead,
            ][rng.random_range(0..4)],
        }),
        30 => {
            if rng.random() {
                C::CMSG_REPOP_REQUEST
            } else {
                C::CMSG_RECLAIM_CORPSE(CMSG_RECLAIM_CORPSE { guid: g })
            }
        }
        31 => {
            if rng.random() {
                C::CMSG_LOGOUT_REQUEST
            } else {
                C::CMSG_LOGOUT_CANCEL
            }
        }
        32 => C::CMSG_SET_ACTION_BUTTON(CMSG_SET_ACTION_BUTTON {
            button: byte(rng),
            action: rng.random(),
            misc: byte(rng),
            action_type: byte(rng),
        }),
        33 => C::CMSG_PET_ACTION(CMSG_PET_ACTION {
            pet: g,
            data: number(rng),
            target: guid(rng, c),
        }),
        34 => C::CMSG_FORCE_RUN_SPEED_CHANGE_ACK(CMSG_FORCE_RUN_SPEED_CHANGE_ACK {
            guid: g,
            counter: number(rng),
            info: movement(rng, c),
            new_speed: float(rng, 7.0),
        }),
        _ => match rng.random_range(0..4) {
            0 => C::CMSG_AREATRIGGER(CMSG_AREATRIGGER {
                trigger_id: number(rng),
            }),
            1 => C::CMSG_NAME_QUERY(CMSG_NAME_QUERY { guid: g }),
            2 => C::CMSG_ITEM_QUERY_SINGLE(CMSG_ITEM_QUERY_SINGLE {
                item: number(rng),
                guid: g,
            }),
            _ => C::CMSG_CREATURE_QUERY(CMSG_CREATURE_QUERY {
                creature: number(rng),
                guid: g,
            }),
        },
    }
}

/// `n` actions, from `seed`, for the world `c`.
fn actions(seed: u64, c: &Ctx, n: usize) -> Vec<Action> {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let m = message(&mut rng, c);
        let mut b = Vec::new();
        // A value the writer refuses (none the pools give, so far) is skipped.
        if m.write_unencrypted_client(&mut b).is_err() {
            continue;
        }
        let opcode = u32::from_le_bytes([b[2], b[3], b[4], b[5]]);
        // With a GM, Bob (the GM) sends the most; Alice a third.
        let bob = if c.gm { rng.random_range(0..3) != 0 } else { rng.random_range(0..3) == 0 };
        // A GM logs out at once (`login::INSTANT_LOGOUT_LEVEL`): his run would end.
        if c.gm && bob && matches!(m, ClientOpcodeMessage::CMSG_LOGOUT_REQUEST) {
            continue;
        }
        out.push(Action {
            who: u8::from(bob),
            opcode,
            body: b.split_off(6),
        });
    }
    out
}

/// The smallest part of `failing` that still fails (chunks taken out while
/// it does, halving them down to one at a time), and its failure: `fails`
/// says why a part fails, `None` if it passes. At most `budget` tries.
async fn shrink<T: Clone, Fut: std::future::Future<Output = Option<String>>>(
    mut failing: Vec<T>,
    mut why: String,
    budget: usize,
    mut fails: impl FnMut(Vec<T>) -> Fut,
) -> (Vec<T>, String) {
    let mut tries = 0;
    let mut chunk = failing.len() / 2;
    while chunk >= 1 && tries < budget {
        let mut start = 0;
        let mut cut_any = false;
        while start < failing.len() && tries < budget {
            let end = (start + chunk).min(failing.len());
            let mut fewer = failing.clone();
            fewer.drain(start..end);
            tries += 1;
            match fails(fewer.clone()).await {
                Some(e) => {
                    failing = fewer;
                    why = e;
                    cut_any = true;
                }
                None => start = end,
            }
        }
        if !cut_any {
            chunk /= 2;
        }
    }
    (failing, why)
}

/// Run a seed's sequence; on a failure, shrink it (each try in a fresh
/// world) and fail the test with the seed and the smallest sequence.
async fn fuzz(seed: u64, n: usize, gm: bool) {
    let ctx = world(gm).await.ctx;
    let list = actions(seed, &ctx, n);
    let ran = run(&list, &ctx).await;
    eprintln!("fuzz seed {seed}: {ran:?}");
    if let Err(why) = ran {
        let (small, small_why) = shrink(list, why.clone(), 200, |fewer| {
            let ctx = ctx.clone();
            async move {
                match run(&fewer, &ctx).await {
                    Err(e) if !e.starts_with("the world came out otherwise") => Some(e),
                    _ => None,
                }
            }
        })
        .await;
        let steps: Vec<String> = small.iter().map(|a| format!("  {a}")).collect();
        panic!(
            "seed {seed}: {why}\nshrunk to {} action(s): {small_why}\n{}",
            small.len(),
            steps.join("\n")
        );
    }
}

/// Two non-GM players and a creature, sent a few hundred hostile packets
/// a run: no panic, the map answering, the invariants holding.
#[tokio::test]
async fn hostile_packets_from_two_players_break_nothing() {
    crate::game::tests_fuzz::count_panics();
    let seed = seed();
    fuzz(seed, rounds(400), false).await;
}

/// The checks catch what they say: a stack made from nothing fails the
/// invariants. Else the fuzz passes blind.
#[tokio::test]
async fn the_invariants_see_an_item_made_from_nothing() {
    let mut w = world(false).await;
    let start = holdings(&w).await;
    assert_eq!(check(&mut w, &start).await, Ok(()));
    let alice = w.ctx.alice;
    w.map
        .query(move |m| {
            let p = m.players.get_mut(&alice).unwrap();
            let n = p.items[0].count();
            p.items[0].set_count(n + 1);
        })
        .await
        .unwrap();
    let broken = check(&mut w, &start).await;
    assert!(
        broken
            .as_ref()
            .is_err_and(|e| e.contains("made from nothing")),
        "{broken:?}"
    );
}

/// Bob a game master, sending GM commands with hostile arguments among
/// the rest: no panic, the map answering, the invariants a GM can't
/// change holding (positions, health, slots).
#[tokio::test]
async fn hostile_gm_commands_break_nothing() {
    crate::game::tests_fuzz::count_panics();
    let seed = seed();
    fuzz(seed, rounds(300), true).await;
}

/// The shrinker finds the smallest failing part: of 500 steps, a failure
/// needing just two of them (a 7 somewhere before a 9) shrinks to those.
#[tokio::test]
async fn a_failure_shrinks_to_what_it_needs() {
    let mut steps: Vec<u32> = (0..500).map(|i| i % 5).collect();
    steps[120] = 7;
    steps[388] = 9;
    let fails = |s: Vec<u32>| async move {
        let seven = s.iter().position(|&x| x == 7)?;
        s[seven..].contains(&9).then(|| "a 7, then a 9".to_owned())
    };
    let (small, why) = shrink(steps, "first".into(), 1000, fails).await;
    assert_eq!(small, vec![7, 9]);
    assert_eq!(why, "a 7, then a 9");
}

/// The checks catch a body dragged off: dead where she fell, Alice moved
/// 30 yards fails them. Else the dead body's check passes blind.
#[tokio::test]
async fn the_invariants_see_a_body_dragged_off() {
    let mut w = world(false).await;
    let start = holdings(&w).await;
    let alice = w.ctx.alice;
    w.map
        .query(move |m| crate::game::map::death::kill(m, alice))
        .await
        .unwrap();
    assert_eq!(check(&mut w, &start).await, Ok(()));
    assert!(w.died_at.contains_key(&alice), "she lies dead");
    w.map
        .query(move |m| m.players.get_mut(&alice).unwrap().movement.position.x += 30.0)
        .await
        .unwrap();
    let broken = check(&mut w, &start).await;
    assert!(
        broken.as_ref().is_err_and(|e| e.contains("from where it was first seen dead")),
        "{broken:?}"
    );
}
