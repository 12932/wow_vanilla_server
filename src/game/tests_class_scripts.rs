//! Class quests of the levelling routes that hang on a script, walked on
//! the real world as a player does them, start to reward: the druids' Body
//! and Heart (the dust at a Moonkin Stone, Lunaclaw, its spirit, Bear
//! Form), and the Horde rogues' Plundering the Plunderers and Mission:
//! Possible But Not Probable.

use std::sync::Arc;
use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::harness::{self, Client};
use crate::game::map::{Map, MapHandle, MapKey, quests};

static DB: std::sync::LazyLock<std::path::PathBuf> =
    std::sync::LazyLock::new(|| crate::game::harness::real_data("db"));

fn have_data() -> bool {
    DB.as_path().join("vmangos.sqlite").exists()
}

/// The real world, its players plain ones: a GM's casts ask for no
/// reagent and no tool, and these quests turn on both.
fn realm() -> Arc<Realm> {
    let mut cfg = harness::test_config();
    cfg.everyone_gm = false;
    let (store, startup) = crate::game::store::Store::open(":memory:").expect("a store");
    Realm::new(cfg, store, startup, harness::load_real(DB.as_path()), None)
}

fn debug() -> bool {
    std::env::var("EVENTS_DEBUG").is_ok()
}

/// A player of `race` and `class` at `level`, in the world, and undying
/// (the load tests' `.god`): hurt as any player, never killed, for the walk
/// is of the quest and not of the fights on its way.
async fn hero(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    class: Class,
    level: u8,
) -> (Client, Guid, MapHandle) {
    let mut c = Client::connect(realm, account);
    let name = format!("{}{}", &account[..1], account[1..].to_lowercase());
    let g = c.enter(&name, race, class).await;
    c.send(CMSG_COMPLETE_CINEMATIC {}).await;
    let map = realm.registry.online(g).expect("online").map();
    map.query(move |m| {
        let data = m.realm.data.clone();
        let p = m.players.get_mut(&g).unwrap();
        crate::game::map::stats::set_level(p, &data, level);
        p.misc.undying = true;
    })
    .await;
    (c, g, map)
}

async fn until(map: &MapHandle, what: impl Fn(&Map) -> bool + Send + Clone + 'static) -> bool {
    within(map, 500, what).await
}

/// Whether `what` comes true of the map within `looks` looks at it, a
/// fiftieth of a second apart.
async fn within(
    map: &MapHandle,
    looks: u32,
    what: impl Fn(&Map) -> bool + Send + Clone + 'static,
) -> bool {
    for _ in 0..looks {
        let w = what.clone();
        if map.query(move |m| w(m)).await.unwrap_or(false) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// [`until`], free to change the map as it looks.
async fn until_mut(
    map: &MapHandle,
    what: impl Fn(&mut Map) -> bool + Send + Clone + 'static,
) -> bool {
    for _ in 0..500 {
        let w = what.clone();
        if map.query(move |m| w(m)).await.unwrap_or(false) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// `c` at `at`, at once.
async fn put(map: &MapHandle, c: &mut Client, at: Vector3d) {
    put_facing(map, c, at, 0.0).await;
}

/// `c` at `at`, facing `o`, at once.
async fn put_facing(map: &MapHandle, c: &mut Client, at: Vector3d, o: f32) {
    let g = c.guid;
    map.query(move |m| m.teleport(g, m.key, at, o)).await;
    c.wait_for("MSG_MOVE_TELEPORT_ACK", |m| {
        matches!(m, ServerOpcodeMessage::MSG_MOVE_TELEPORT_ACK(_)).then_some(())
    })
    .await;
    c.send(MSG_MOVE_TELEPORT_ACK_Client {
        guid: g,
        movement_counter: c.teleport_order(),
        time: Default::default(),
    })
    .await;
    assert!(
        until(map, move |m| m
            .players
            .get(&g)
            .is_some_and(|p| p.teleport.is_none()))
        .await,
        "teleported"
    );
}

/// `c` at `at` in map `id`, by a teleport across maps if need be: the
/// map they are in then.
async fn go(realm: &Arc<Realm>, c: &mut Client, id: u32, at: Vector3d) -> MapHandle {
    let g = c.guid;
    let from = realm.registry.online(g).expect("online").map();
    let here = from.query(|m| m.key.map).await.unwrap();
    if here == id {
        put(&from, c, at).await;
        return from;
    }
    from.call(move |m| m.teleport(g, MapKey::world(id), at, 0.0));
    c.wait_for("SMSG_NEW_WORLD", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_NEW_WORLD(_)).then_some(())
    })
    .await;
    c.send(MSG_MOVE_WORLDPORT_ACK {}).await;
    c.sees(g).await;
    realm.registry.online(g).expect("online").map()
}

fn dist(a: Vector3d, b: Vector3d) -> f32 {
    crate::game::map::combat::dist(a, b)
}

/// Two yards off `at`.
fn beside(at: Vector3d) -> Vector3d {
    Vector3d {
        x: at.x + 2.0,
        y: at.y,
        z: at.z,
    }
}

/// The living creature of `entry` nearest `at`, within `yards`.
fn creature_near(m: &Map, entry: u32, at: Vector3d, yards: f32) -> Option<(Guid, Vector3d)> {
    m.creatures
        .iter()
        .filter(|(_, c)| c.entry == entry && c.alive() && dist(c.position, at) <= yards)
        .map(|(_, c)| (c.guid, c.position))
        .min_by(|a, b| dist(a.1, at).total_cmp(&dist(b.1, at)))
}

/// The object of `entry` nearest `at`, within `yards`.
fn object_near(m: &Map, entry: u32, at: Vector3d, yards: f32) -> Option<(Guid, Vector3d)> {
    m.gameobjects
        .iter()
        .filter(|(_, o)| o.entry == entry && dist(o.position, at) <= yards)
        .map(|(_, o)| (o.guid, o.position))
        .min_by(|a, b| dist(a.1, at).total_cmp(&dist(b.1, at)))
}

/// Where the creature `entry` is spawned: its map and place.
fn spawn_of(realm: &Realm, entry: u32) -> (u32, Vector3d) {
    let mut all: Vec<_> = realm
        .data
        .creature_spawns
        .values()
        .flatten()
        .filter(|s| s.entries.contains(&entry))
        .map(|s| (s.guid, s.map, s.x, s.y, s.z))
        .collect();
    all.sort_by_key(|s| s.0);
    let s = all.first().unwrap_or_else(|| panic!("{entry} spawned"));
    (
        s.1,
        Vector3d {
            x: s.2,
            y: s.3,
            z: s.4,
        },
    )
}

/// `c` beside the spawned creature `entry`, in its sight: the map and the
/// creature.
async fn visit(realm: &Arc<Realm>, c: &mut Client, entry: u32) -> (MapHandle, Guid) {
    let (id, at) = spawn_of(realm, entry);
    let map = go(realm, c, id, beside(at)).await;
    let (who, at) = map
        .query(move |m| creature_near(m, entry, at, 200.0))
        .await
        .flatten()
        .unwrap_or_else(|| panic!("{entry} here"));
    put(&map, c, beside(at)).await;
    let g = c.guid;
    assert!(
        until(&map, move |m| m
            .creature(who)
            .is_some_and(|c| c.observers.contains(&g)))
        .await,
        "{entry} in sight"
    );
    (map, who)
}

fn logged(m: &Map, g: Guid, quest: u32) -> bool {
    m.players[&g].journal.has(quest)
}

fn done(m: &Map, g: Guid, quest: u32) -> bool {
    let p = &m.players[&g];
    let q = m.realm.data.npc.quests.get(&quest).expect("quest");
    p.journal
        .slot_of(quest)
        .is_some_and(|s| quests::complete(p, q, &p.journal.log[s]))
}

fn rewarded(m: &Map, g: Guid, quest: u32) -> bool {
    m.players[&g].journal.rewarded.contains(&quest)
}

fn has_item(m: &Map, g: Guid, entry: u32) -> bool {
    m.players[&g].items.iter().any(|i| i.entry == entry)
}

fn knows(m: &Map, g: Guid, spell: u32) -> bool {
    m.players[&g].spells.contains(&spell)
}

/// Take `quest` from the spawned creature `giver`, as the client asks for
/// it, the quests of `before` done: the map it is in.
async fn take(
    realm: &Arc<Realm>,
    c: &mut Client,
    giver: u32,
    quest: u32,
    before: &'static [u32],
) -> MapHandle {
    let g = c.guid;
    let (map, who) = visit(realm, c, giver).await;
    map.query(move |m| {
        m.players
            .get_mut(&g)
            .unwrap()
            .journal
            .rewarded
            .extend(before.iter().copied());
    })
    .await;
    c.send(CMSG_QUESTGIVER_ACCEPT_QUEST {
        guid: who,
        quest_id: quest,
    })
    .await;
    assert!(
        until(&map, move |m| logged(m, g, quest)).await,
        "{quest} taken from {giver}"
    );
    map
}

/// Turn `quest` in at the spawned creature `ender`, as the client does,
/// once it is a quest giver: one busy with a quest's start script (Wrenix
/// for thirteen seconds, at his apparatus) isn't until it ends.
async fn turn_in(realm: &Arc<Realm>, c: &mut Client, ender: u32, quest: u32) -> MapHandle {
    let g = c.guid;
    let (map, who) = visit(realm, c, ender).await;
    assert!(
        within(&map, 1500, move |m| m.creature(who).is_some_and(|c| {
            c.fields.get_u32(crate::game::fields::UNIT_NPC_FLAGS) & NPC_FLAG_QUESTGIVER != 0
        }))
        .await,
        "{ender} gives and takes quests"
    );
    c.send(CMSG_QUESTGIVER_CHOOSE_REWARD {
        guid: who,
        quest_id: quest,
        reward: 0,
    })
    .await;
    let went = until(&map, move |m| rewarded(m, g, quest)).await;
    let how = map.query(move |m| standing(m, g)).await;
    assert!(went, "{quest} rewarded by {ender}: {how:?}");
    map
}

/// How `g` stands, for a failed step's message: alive or not, their
/// health, whether they fight, and what they carry.
fn standing(m: &Map, g: Guid) -> String {
    let p = &m.players[&g];
    let fighting = p.fields.get_u32(crate::game::fields::UNIT_FIELD_FLAGS)
        & crate::game::map::player::UNIT_FLAG_IN_COMBAT
        != 0;
    let carried: Vec<u32> = p.items.iter().map(|i| i.entry).collect();
    format!(
        "{:?}, health {:?}, fighting {fighting}, looting {:?}, carrying {carried:?}",
        p.death,
        health(m, g),
        p.looting
    )
}

/// `g` is hard to kill and rested: their energy full, their cooldowns
/// over.
fn hardy(m: &mut Map, g: Guid) {
    if let Some(p) = m.players.get_mut(&g) {
        p.fields
            .set_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH, 1_000_000);
        p.fields
            .set_u32(crate::game::fields::UNIT_FIELD_HEALTH, 1_000_000);
        p.fields
            .set_u32(crate::game::fields::UNIT_FIELD_POWER1 + 3, 100);
        p.caster.gcd_until = None;
        p.caster.cooldowns.clear();
        p.caster.category_cooldowns.clear();
    }
}

/// `c` uses the item `item` of their bags, aimed at `targets`.
async fn use_item(c: &mut Client, map: &MapHandle, item: u32, targets: SpellCastTargets) {
    let g = c.guid;
    let (bag, slot) = map
        .query(move |m| {
            hardy(m, g);
            m.players[&g]
                .items
                .iter()
                .find(|i| i.entry == item)
                .map(|i| (i.bag, i.slot))
        })
        .await
        .flatten()
        .unwrap_or_else(|| panic!("item {item} in the bags"));
    c.send(CMSG_USE_ITEM {
        bag_index: bag,
        bag_slot: slot,
        spell_index: 0,
        targets,
    })
    .await;
}

/// No target: the caster's own.
fn at_self() -> SpellCastTargets {
    SpellCastTargets {
        target_flags: SpellCastTargets_SpellCastTargetFlags::empty(),
    }
}

/// The cast `g` has under way ends now.
fn finish_cast(m: &mut Map, g: Guid) {
    let now = m.now;
    if let Some(c) = m
        .players
        .get_mut(&g)
        .and_then(|p| p.caster.casting.as_mut())
    {
        c.ends = now;
    }
    crate::game::map::spells::update(m);
}

fn health(m: &Map, g: Guid) -> (u32, u32) {
    m.unit_fields(g).map_or((0, 0), |f| {
        (
            f.get_u32(crate::game::fields::UNIT_FIELD_HEALTH),
            f.get_u32(crate::game::fields::UNIT_FIELD_MAXHEALTH),
        )
    })
}

/// `c` fights `victim` to its death: the swing asked for as the client
/// asks, and a fifth of its health a blow besides, so that the fight is
/// over in a second and not a minute.
async fn kill(c: &mut Client, map: &MapHandle, victim: Guid) {
    let g = c.guid;
    c.send(CMSG_ATTACKSWING { guid: victim }).await;
    assert!(
        until_mut(map, move |m| {
            hardy(m, g);
            let (now, max) = health(m, victim);
            if now == 0 {
                return true;
            }
            crate::game::map::combat::deal_damage(m, g, victim, (max / 5).max(1));
            false
        })
        .await,
        "{victim} killed"
    );
}

/// What `npc`'s gossip shows `c`: its options, as (id, text).
async fn gossip(c: &mut Client, npc: Guid) -> Vec<(u32, String)> {
    c.send(CMSG_GOSSIP_HELLO { guid: npc }).await;
    c.wait_for("the gossip menu", |m| match m {
        ServerOpcodeMessage::SMSG_GOSSIP_MESSAGE(g) if g.guid == npc => Some(
            g.gossips
                .iter()
                .map(|o| (o.id, o.message.clone()))
                .collect(),
        ),
        _ => None,
    })
    .await
}

async fn choose(c: &Client, npc: Guid, option: u32) {
    c.send(CMSG_GOSSIP_SELECT_OPTION {
        guid: npc,
        gossip_list_id: option,
        unknown: None,
    })
    .await;
}

const LUNACLAW: u32 = 12138;
const LUNACLAW_SPIRIT: u32 = 12144;
const MOONKIN_STONE: u32 = 177525;
const BEAR_FORM: u32 = 5487;
const GROWL: u32 = 6795;
const MAUL: u32 = 6807;

/// Body and Heart, a druid's last step to Bear Form: the dust the quest
/// gives, used at the Moonkin Stone `stone`, brings Lunaclaw; killed, it
/// leaves its spirit, which grants the quest when asked; the trainer's
/// reward teaches Bear Form, Growl and Maul.
async fn body_and_heart(
    realm: &Arc<Realm>,
    account: &str,
    race: Race,
    (quest, before): (u32, &'static [u32]),
    trainer: u32,
    dust: u32,
    stone: Vector3d,
) {
    let (mut c, g, _) = hero(realm, account, race, Class::Druid, 10).await;
    let map = take(realm, &mut c, trainer, quest, before).await;
    assert_eq!(
        map.query(move |m| (has_item(m, g, dust), knows(m, g, BEAR_FORM)))
            .await,
        Some((true, false)),
        "{quest}: the dust given with the quest, no Bear Form yet"
    );

    // At the stone: no Lunaclaw until the dust is used.
    let map = go(realm, &mut c, 1, beside(stone)).await;
    let rock = map
        .query(move |m| object_near(m, MOONKIN_STONE, stone, 5.0))
        .await
        .flatten()
        .expect("the Moonkin Stone");
    assert!(
        until(&map, move |m| m
            .gameobject(rock.0)
            .is_some_and(|o| o.observers.contains(&g)))
        .await,
        "{quest}: the stone in sight"
    );
    assert_eq!(
        map.query(move |m| creature_near(m, LUNACLAW, stone, 200.0).is_some())
            .await,
        Some(false),
        "{quest}: no Lunaclaw before the dust"
    );
    use_item(&mut c, &map, dust, at_self()).await;
    assert!(
        until_mut(&map, move |m| {
            finish_cast(m, g);
            creature_near(m, LUNACLAW, stone, 200.0).is_some()
        })
        .await,
        "{quest}: the dust brings Lunaclaw"
    );
    let lunaclaw = map
        .query(move |m| creature_near(m, LUNACLAW, stone, 200.0))
        .await
        .flatten()
        .unwrap();
    if debug() {
        eprintln!("{quest}: Lunaclaw at {:?}", lunaclaw.1);
    }

    // Fought where it stands: its death leaves its spirit.
    put(&map, &mut c, beside(lunaclaw.1)).await;
    kill(&mut c, &map, lunaclaw.0).await;
    assert!(
        until(&map, move |m| creature_near(
            m,
            LUNACLAW_SPIRIT,
            lunaclaw.1,
            200.0
        )
        .is_some())
        .await,
        "{quest}: Lunaclaw's death leaves its spirit"
    );
    let spirit = map
        .query(move |m| creature_near(m, LUNACLAW_SPIRIT, lunaclaw.1, 200.0))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, beside(spirit.1)).await;
    assert!(
        until(&map, move |m| m
            .creature(spirit.0)
            .is_some_and(|c| c.observers.contains(&g)))
        .await,
        "{quest}: the spirit in sight"
    );

    // The spirit, asked, grants it.
    let options = gossip(&mut c, spirit.0).await;
    if debug() {
        eprintln!("{quest}: the spirit offers {options:?}");
    }
    let ask = options
        .iter()
        .find(|(_, text)| text.contains("grant me the strength"))
        .unwrap_or_else(|| panic!("{quest}: the spirit's option, of {options:?}"))
        .0;
    choose(&c, spirit.0, ask).await;
    assert!(
        until(&map, move |m| done(m, g, quest)).await,
        "{quest}: granted by the spirit"
    );

    let map = turn_in(realm, &mut c, trainer, quest).await;
    assert!(
        until(&map, move |m| knows(m, g, BEAR_FORM)
            && knows(m, g, GROWL)
            && knows(m, g, MAUL))
        .await,
        "{quest}: Bear Form, Growl and Maul learned"
    );
}

/// A tauren druid does Body and Heart (6002) at the Moonkin Stone west of
/// Camp Taurajo and learns Bear Form of Turak Runetotem.
#[tokio::test]
#[ignore = "extended"]
async fn a_tauren_druid_faces_lunaclaw_and_learns_bear_form() {
    if !have_data() {
        return;
    }
    let realm = realm();
    let stone = Vector3d {
        x: -2500.09,
        y: -1633.34,
        z: 91.8455,
    };
    body_and_heart(
        &realm,
        "TAURENDRUID",
        Race::Tauren,
        (6002, &[5932]),
        3033,
        15710,
        stone,
    )
    .await;
}

/// A night elf druid does Body and Heart (6001) at the Moonkin Stone east
/// of Auberdine and learns Bear Form of Mathrengyl Bearwalker.
#[tokio::test]
#[ignore = "extended"]
async fn a_night_elf_druid_faces_lunaclaw_and_learns_bear_form() {
    if !have_data() {
        return;
    }
    let realm = realm();
    let stone = Vector3d {
        x: 6326.02,
        y: 92.7316,
        z: 21.9514,
    };
    body_and_heart(
        &realm,
        "ELFDRUID",
        Race::NightElf,
        (6001, &[5931]),
        4217,
        15208,
        stone,
    )
    .await;
}

/// At the unit `target`.
fn at_unit(target: Guid) -> SpellCastTargets {
    crate::game::map::spells::wire_targets(&crate::game::map::spells::Targets {
        unit: Some(target),
        ..Default::default()
    })
}

/// At the game object `object`.
fn at_object(object: Guid) -> SpellCastTargets {
    SpellCastTargets {
        target_flags: SpellCastTargets_SpellCastTargetFlags::empty().set_unit(
            SpellCastTargets_SpellCastTargetFlags_Unit::Gameobject { gameobject: object },
        ),
    }
}

/// `g` learns `spells` as a trainer teaches them, with the skills they
/// bring.
fn learn(m: &mut Map, g: Guid, spells: &[u32]) {
    for s in spells {
        crate::game::map::spells::learn(m, g, *s);
    }
}

/// The map's scripts and creature timers `by` on: what waits on them
/// comes sooner.
fn skip(m: &mut Map, by: Duration) {
    for r in m.scripts.runs.iter_mut() {
        if let Some(t) = r.started.checked_sub(by) {
            r.started = t;
        }
    }
    let all: Vec<Guid> = m.creatures.iter().map(|(_, c)| c.guid).collect();
    for g in all {
        if let Some(s) = crate::game::map::event_ai::scripted_mut(m, g) {
            for t in s.timers.iter_mut().flatten() {
                if let Some(sooner) = t.checked_sub(by) {
                    *t = sooner;
                }
            }
        }
    }
}

/// `c` loots `item` from the corpse `from`, as the client does: the
/// window opened, the item taken from its slot, the window closed.
async fn loot(c: &mut Client, map: &MapHandle, from: Guid, item: u32) {
    c.send(CMSG_LOOT { guid: from }).await;
    take_loot(c, map, from, item).await;
}

/// `c` takes `item` from the loot window `from` shows them (a corpse's, a
/// picked pocket's, an opened chest's) and closes it.
async fn take_loot(c: &mut Client, map: &MapHandle, from: Guid, item: u32) {
    let g = c.guid;
    assert!(
        until(map, move |m| m.players[&g].looting == Some(from)).await,
        "the loot window of {from}"
    );
    let slot = map
        .query(move |m| {
            let loot = match m.creature(from) {
                Some(c) => c.loot.as_ref(),
                None => m.gameobject(from).and_then(|o| o.loot.as_ref()),
            };
            loot.and_then(|l| l.items.iter().position(|s| s.item == item))
        })
        .await
        .flatten()
        .unwrap_or_else(|| panic!("item {item} in the loot of {from}"));
    c.send(CMSG_AUTOSTORE_LOOT_ITEM {
        item_slot: slot as u8,
    })
    .await;
    assert!(
        until(map, move |m| has_item(m, g, item)).await,
        "item {item} taken"
    );
    c.send(CMSG_LOOT_RELEASE { guid: from }).await;
    assert!(
        until(map, move |m| m.players[&g].looting.is_none()).await,
        "the loot window closed"
    );
}

const WRENIX: u32 = 7161;
const APPARATUS: u32 = 7166;
const POLLY: u32 = 7167;
const POLLY_JR: u32 = 7168;
const JEWEL_OF_THE_SOUTHSEA: u32 = 123462;
const ECAC: u32 = 7970;
const THIEVES_TOOLS: u32 = 5060;
const SOUTHSEA_TREASURE: u32 = 7968;
const PICK_LOCK: u32 = 1804;
const LOCKPICKING: u32 = 633;

/// Plundering the Plunderers (2381), the Horde rogue's quest at 16: the
/// E.C.A.C. and the Thieves' Tools of Wrenix's Gizmotronic Apparatus; the
/// lock of The Jewel of the Southsea picked in the pirates' hold, which
/// brings Polly; the E.C.A.C. fed to her leaves a Polly a rogue can kill,
/// who has the Southsea Treasure.
#[tokio::test]
#[ignore = "extended"]
async fn a_horde_rogue_plunders_the_plunderers() {
    const QUEST: u32 = 2381;
    if !have_data() {
        return;
    }
    let realm = realm();
    let (mut c, g, _) = hero(&realm, "ORCROGUE", Race::Orc, Class::Rogue, 16).await;
    let map = take(&realm, &mut c, WRENIX, QUEST, &[2379, 2382]).await;

    // The apparatus beside him: a button for each.
    let (map2, apparatus) = visit(&realm, &mut c, APPARATUS).await;
    let options = gossip(&mut c, apparatus).await;
    if debug() {
        eprintln!("{QUEST}: the apparatus offers {options:?}");
    }
    for (word, item) in [("E.C.A.C.", ECAC), ("Thieves' Tools", THIEVES_TOOLS)] {
        let button = options
            .iter()
            .find(|(_, text)| text.contains(word))
            .unwrap_or_else(|| panic!("{QUEST}: the button for {word}, of {options:?}"))
            .0;
        choose(&c, apparatus, button).await;
        assert!(
            until(&map2, move |m| has_item(m, g, item)).await,
            "{QUEST}: {word} from the apparatus"
        );
        // The menu again for the other button, as the client asks.
        let _ = gossip(&mut c, apparatus).await;
    }
    let _ = map;

    // In the hold: Pick Lock, as their trainer teaches it at 16, and the
    // skill the guide has them raise on the strongboxes above.
    let jewel_at = Vector3d {
        x: -1457.65,
        y: -3958.54,
        z: 0.242073,
    };
    let map = go(&realm, &mut c, 1, beside(jewel_at)).await;
    let jewel = map
        .query(move |m| object_near(m, JEWEL_OF_THE_SOUTHSEA, jewel_at, 5.0))
        .await
        .flatten()
        .expect("The Jewel of the Southsea")
        .0;
    assert!(
        until(&map, move |m| m
            .gameobject(jewel)
            .is_some_and(|o| o.observers.contains(&g)))
        .await,
        "{QUEST}: the Jewel in sight"
    );
    map.query(move |m| {
        learn(m, g, &[PICK_LOCK]);
        let p = m.players.get_mut(&g).unwrap();
        crate::game::map::skills::set_value(p, LOCKPICKING, 70);
        hardy(m, g);
    })
    .await;
    if debug() {
        let skill = map
            .query(move |m| crate::game::map::skills::value(&m.players[&g], LOCKPICKING))
            .await;
        eprintln!("{QUEST}: lockpicking {skill:?}");
    }
    c.send(CMSG_CAST_SPELL {
        spell: PICK_LOCK,
        targets: at_object(jewel),
    })
    .await;
    assert!(
        until_mut(&map, move |m| {
            finish_cast(m, g);
            skip(m, Duration::from_secs(1));
            creature_near(m, POLLY, jewel_at, 100.0).is_some()
        })
        .await,
        "{QUEST}: the lock picked, Polly comes"
    );
    let polly = map
        .query(move |m| creature_near(m, POLLY, jewel_at, 100.0))
        .await
        .flatten()
        .unwrap();
    if debug() {
        eprintln!("{QUEST}: Polly at {:?}", polly.1);
    }
    // The Jewel is a quest object, not a chest: nothing to loot. And Polly
    // alone came: the Polly to fight waits on the cracker.
    assert_eq!(
        map.query(move |m| (
            m.players[&g].looting,
            creature_near(m, POLLY_JR, jewel_at, 100.0).is_some()
        ))
        .await,
        Some((None, false)),
        "{QUEST}: no loot window on the Jewel, no Polly to fight yet"
    );

    // The cracker, fed to her: she is gone, and one Polly a rogue can
    // fight is left.
    use_item(&mut c, &map, ECAC, at_unit(polly.0)).await;
    assert!(
        until_mut(&map, move |m| {
            finish_cast(m, g);
            creature_near(m, POLLY_JR, jewel_at, 100.0).is_some()
        })
        .await,
        "{QUEST}: the E.C.A.C. leaves a Polly to fight"
    );
    assert!(
        until(&map, move |m| creature_near(m, POLLY, jewel_at, 100.0)
            .is_none())
        .await,
        "{QUEST}: and the Polly who came is gone"
    );
    assert_eq!(
        map.query(move |m| (
            m.creatures
                .iter()
                .filter(|(_, c)| c.entry == POLLY_JR && c.alive())
                .count(),
            has_item(m, g, ECAC)
        ))
        .await,
        Some((1, false)),
        "{QUEST}: one Polly to fight, and the cracker eaten"
    );
    let junior = map
        .query(move |m| creature_near(m, POLLY_JR, jewel_at, 100.0))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, beside(junior.1)).await;
    kill(&mut c, &map, junior.0).await;
    loot(&mut c, &map, junior.0, SOUTHSEA_TREASURE).await;
    assert_eq!(map.query(move |m| done(m, g, QUEST)).await, Some(true));
    turn_in(&realm, &mut c, WRENIX, QUEST).await;
}

/// `c` casts `spell` at `targets`, rested.
async fn cast(c: &mut Client, map: &MapHandle, spell: u32, targets: SpellCastTargets) {
    let g = c.guid;
    map.query(move |m| hardy(m, g)).await;
    c.send(CMSG_CAST_SPELL { spell, targets }).await;
}

fn fighting(m: &Map, g: Guid) -> bool {
    m.players[&g]
        .fields
        .get_u32(crate::game::fields::UNIT_FIELD_FLAGS)
        & crate::game::map::player::UNIT_FLAG_IN_COMBAT
        != 0
}

fn stealthed(m: &Map, g: Guid) -> bool {
    m.players[&g]
        .auras
        .has(crate::game::map::auras::AURA_MOD_STEALTH)
}

fn has_aura(m: &Map, who: Guid, spell: u32) -> bool {
    crate::game::map::auras::auras(m, who).is_some_and(|a| a.has_spell(spell))
}

fn dead(m: &Map, who: Guid) -> bool {
    m.creature(who).is_none_or(|c| !c.alive())
}

/// What `g`'s log counts for `quest`'s creatures.
fn counted(m: &Map, g: Guid, quest: u32) -> [u32; 4] {
    let j = &m.players[&g].journal;
    j.slot_of(quest).map_or([0; 4], |s| j.log[s].kills)
}

/// Where a creature stands and faces, and the place a yard and a half
/// behind it.
fn back_of(m: &Map, who: Guid) -> (Vector3d, f32) {
    let c = m.creature(who).expect("the creature");
    let (at, o) = (c.position, c.orientation);
    (
        Vector3d {
            x: at.x - 1.5 * o.cos(),
            y: at.y - 1.5 * o.sin(),
            z: at.z,
        },
        o,
    )
}

/// `c` breaks off, as a rogue runs from a pull gone wrong: away to
/// `haven`, until nothing hunts them.
async fn retreat(map: &MapHandle, c: &mut Client, haven: Vector3d) {
    let g = c.guid;
    put(map, c, haven).await;
    assert!(
        within(map, 3000, move |m| !fighting(m, g)).await,
        "out of the fight"
    );
}

/// `c` comes up behind `who` as a rogue does: out of any fight first (by
/// way of `haven`), in stealth, a yard and a half behind it and facing as
/// it faces.
async fn sneak_behind(map: &MapHandle, c: &mut Client, who: Guid, haven: Vector3d) {
    let g = c.guid;
    // Something may come for them as they hide: away, and again.
    let mut hidden = false;
    for _ in 0..5 {
        if map.query(move |m| fighting(m, g)).await.unwrap() {
            retreat(map, c, haven).await;
        }
        if !map.query(move |m| stealthed(m, g)).await.unwrap() {
            cast(c, map, STEALTH, at_self()).await;
        }
        if within(map, 100, move |m| stealthed(m, g)).await {
            hidden = true;
            break;
        }
        put(map, c, haven).await;
    }
    let how = map.query(move |m| standing(m, g)).await;
    assert!(hidden, "in stealth: {how:?}");
    let (at, o) = map.query(move |m| back_of(m, who)).await.unwrap();
    put_facing(map, c, at, o).await;
}

/// `c` opens on `who` from stealth with `spell`, until `landed` says it
/// did: one that walks may have turned as the rogue came up.
async fn open_on(
    map: &MapHandle,
    c: &mut Client,
    who: Guid,
    spell: u32,
    haven: Vector3d,
    landed: impl Fn(&Map) -> bool + Send + Clone + 'static,
) {
    let g = c.guid;
    for _ in 0..5 {
        sneak_behind(map, c, who, haven).await;
        cast(c, map, spell, at_unit(who)).await;
        if within(map, 150, landed.clone()).await {
            return;
        }
        if debug() {
            let how = map
                .query(move |m| {
                    let c = m.creature(who).map(|c| (c.position, c.orientation));
                    (standing(m, g), m.position_of(g), c)
                })
                .await;
            eprintln!("spell {spell} not landed on {who}: {how:?}");
        }
    }
    let how = map.query(move |m| standing(m, g)).await;
    panic!("spell {spell} never landed on {who}: {how:?}");
}

/// `c` builds a combo point on `who` with Sinister Strike and spends it on
/// `finisher`, until `landed` says it did.
async fn finish_on(
    map: &MapHandle,
    c: &mut Client,
    who: Guid,
    finisher: u32,
    landed: impl Fn(&Map) -> bool + Send + Clone + 'static,
) {
    let g = c.guid;
    for _ in 0..8 {
        let (at, o) = map.query(move |m| back_of(m, who)).await.unwrap();
        put_facing(map, c, at, o).await;
        cast(c, map, SINISTER_STRIKE, at_unit(who)).await;
        if !within(map, 100, move |m| m.players[&g].caster.combo_points > 0).await {
            continue;
        }
        cast(c, map, finisher, at_unit(who)).await;
        if within(map, 150, landed.clone()).await {
            return;
        }
    }
    let how = map.query(move |m| standing(m, g)).await;
    panic!("spell {finisher} never landed on {who}: {how:?}");
}

/// The living creatures of `entry` within `yards` of `at`, nearest first.
fn all_near(m: &Map, entry: u32, at: Vector3d, yards: f32) -> Vec<Guid> {
    let mut all: Vec<(Guid, f32)> = m
        .creatures
        .iter()
        .filter(|(_, c)| c.entry == entry && c.alive() && dist(c.position, at) <= yards)
        .map(|(_, c)| (c.guid, dist(c.position, at)))
        .collect();
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    all.into_iter().map(|(g, _)| g).collect()
}

const SHENTHUL: u32 = 3401;
const FIZZULE: u32 = 7233;
const SILIXIZ: u32 = 7287;
const GALLYWIX: u32 = 7288;
const LOOKOUT: u32 = 7307;
const PATROLLER: u32 = 7308;
const DRONE: u32 = 7310;
const GALLYWIXS_LOCKBOX: u32 = 129127;
const FLARE_GUN: u32 = 8051;
const FIZZULES_WHISTLE: u32 = 8066;
const TOWER_KEY: u32 = 8072;
const CACHE_OF_ZANZILS_MIXTURE: u32 = 8073;
const GALLYWIXS_HEAD: u32 = 8074;
const STEALTH: u32 = 1784;
const PICK_POCKET: u32 = 921;
const SINISTER_STRIKE: u32 = 1752;
const EVISCERATE: u32 = 2098;
const GARROTE: u32 = 703;
const AMBUSH: u32 = 8676;
const RUPTURE: u32 = 1943;
const LUNG_PUNCTURE: u32 = 10266;
const SLUSH: u32 = 10267;
const DECIMATE: u32 = 10268;
const SALUTE: u32 = 78;
const UNIT_FLAG_IMMUNE_TO_PLAYER: u32 = 0x100;
const NPC_FLAG_QUESTGIVER: u32 = 0x2;
const FRIENDLY: u32 = 35;

/// Mission: Possible But Not Probable (2478), the Horde rogue's quest at
/// 20, from Deep Cover on: Taskmaster Fizzule, an enemy until two flares
/// and a salute, gives it; Foreman Silixiz's pocket has the tower key; in
/// the tower each of the Venture Co. falls to its move (a drone to an
/// Ambush, a patroller to Rupture, a lookout to Eviscerate), an Ambush
/// halves Gallywix, whose head and whose lockbox finish it.
#[tokio::test]
#[ignore = "extended"]
async fn a_horde_rogue_does_the_mission_possible_but_not_probable() {
    const QUEST: u32 = 2478;
    const DEEP_COVER: u32 = 2458;
    if !have_data() {
        return;
    }
    let realm = realm();
    let (mut c, g, _) = hero(&realm, "TROLLROGUE", Race::Troll, Class::Rogue, 20).await;

    // Deep Cover, of Shenthul: its Flare Gun comes with it. What a rogue
    // of 20 has of their trainer, and the tools of a rogue's vendor.
    let map = take(&realm, &mut c, SHENTHUL, DEEP_COVER, &[2460]).await;
    let (_, haven) = spawn_of(&realm, SHENTHUL);
    let haven = beside(haven);
    map.query(move |m| {
        learn(
            m,
            g,
            &[
                STEALTH,
                PICK_POCKET,
                SINISTER_STRIKE,
                EVISCERATE,
                GARROTE,
                AMBUSH,
                RUPTURE,
                PICK_LOCK,
            ],
        );
        let p = m.players.get_mut(&g).unwrap();
        crate::game::map::skills::set_value(p, LOCKPICKING, 100);
        crate::game::map::inventory::add_item(m, g, THIEVES_TOOLS, 1, false).expect("room");
        hardy(m, g);
    })
    .await;
    assert_eq!(
        map.query(move |m| has_item(m, g, FLARE_GUN)).await,
        Some(true),
        "the Flare Gun given with Deep Cover"
    );

    // Fizzule, from well out of his reach: he gives nothing yet.
    let (id, home) = spawn_of(&realm, FIZZULE);
    let far = Vector3d {
        x: home.x + 60.0,
        ..home
    };
    let map = go(&realm, &mut c, id, far).await;
    assert!(
        until(&map, move |m| creature_near(m, FIZZULE, home, 200.0)
            .is_some())
        .await,
        "Taskmaster Fizzule at his post"
    );
    let (fizzule, at) = map
        .query(move |m| creature_near(m, FIZZULE, home, 200.0))
        .await
        .flatten()
        .unwrap();
    put(
        &map,
        &mut c,
        Vector3d {
            x: at.x + 45.0,
            ..at
        },
    )
    .await;
    assert!(
        until(&map, move |m| m
            .creature(fizzule)
            .is_some_and(|c| c.observers.contains(&g)))
        .await,
        "Fizzule in sight"
    );
    let flags = move |m: &Map| {
        let f = &m.creature(fizzule).expect("Fizzule").fields;
        (
            f.get_u32(crate::game::fields::UNIT_FIELD_FLAGS) & UNIT_FLAG_IMMUNE_TO_PLAYER != 0,
            f.get_u32(crate::game::fields::UNIT_FIELD_FACTIONTEMPLATE) == FRIENDLY,
            f.get_u32(crate::game::fields::UNIT_NPC_FLAGS) & NPC_FLAG_QUESTGIVER != 0,
        )
    };
    assert_eq!(
        map.query(move |m| flags(m)).await,
        Some((false, false, false)),
        "Fizzule an enemy, with no quest to give"
    );

    // The first flare: he will not fight. The second: a friend. The
    // salute: he has his quests.
    use_item(&mut c, &map, FLARE_GUN, at_unit(fizzule)).await;
    assert!(
        until(&map, move |m| flags(m).0).await,
        "the first flare: Fizzule will not fight"
    );
    assert!(
        !within(&map, 50, move |m| flags(m).1).await,
        "one flare makes him no friend"
    );
    use_item(&mut c, &map, FLARE_GUN, at_unit(fizzule)).await;
    assert!(
        within(&map, 100, move |m| flags(m).1).await,
        "the second flare makes him a friend"
    );
    assert_eq!(
        map.query(move |m| flags(m)).await,
        Some((true, true, false)),
        "and he gives no quest before the salute"
    );
    let at = map
        .query(move |m| m.creature(fizzule).map(|c| c.position))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, beside(at)).await;
    c.send(CMSG_TEXT_EMOTE {
        text_emote: TextEmote::try_from(SALUTE).unwrap(),
        emote: 0,
        target: fizzule,
    })
    .await;
    assert!(
        until(&map, move |m| flags(m).2).await,
        "the salute: Fizzule gives his quests"
    );

    // Deep Cover ends with him, and the mission starts.
    let at = map
        .query(move |m| m.creature(fizzule).map(|c| c.position))
        .await
        .flatten()
        .unwrap();
    put(&map, &mut c, beside(at)).await;
    c.send(CMSG_QUESTGIVER_CHOOSE_REWARD {
        guid: fizzule,
        quest_id: DEEP_COVER,
        reward: 0,
    })
    .await;
    assert!(
        until(&map, move |m| rewarded(m, g, DEEP_COVER)).await,
        "Deep Cover rewarded by Fizzule"
    );
    c.send(CMSG_QUESTGIVER_ACCEPT_QUEST {
        guid: fizzule,
        quest_id: QUEST,
    })
    .await;
    assert!(
        until(&map, move |m| logged(m, g, QUEST)).await,
        "{QUEST} taken from Fizzule"
    );
    assert_eq!(
        map.query(move |m| has_item(m, g, FIZZULES_WHISTLE)).await,
        Some(true),
        "Fizzule's Whistle for Deep Cover"
    );

    // The foreman at the tower's foot: his pocket, picked unseen.
    let (_, tower) = spawn_of(&realm, SILIXIZ);
    put(
        &map,
        &mut c,
        Vector3d {
            x: tower.x - 40.0,
            ..tower
        },
    )
    .await;
    assert!(
        until(&map, move |m| creature_near(m, SILIXIZ, tower, 50.0)
            .is_some())
        .await,
        "Foreman Silixiz at the tower"
    );
    let silixiz = map
        .query(move |m| creature_near(m, SILIXIZ, tower, 50.0))
        .await
        .flatten()
        .unwrap()
        .0;
    open_on(&map, &mut c, silixiz, PICK_POCKET, haven, move |m| {
        m.players[&g].looting == Some(silixiz)
    })
    .await;
    take_loot(&mut c, &map, silixiz, TOWER_KEY).await;

    // The drones on the ground floor: an Ambush opens a vein, and the
    // move alone would not kill a beast of 25. A Garrote opens one too,
    // but hurts nothing as it lands: the drone would die untapped, the
    // kill nobody's. The route's guide says Ambush.
    for n in 0..2u32 {
        let drone = map
            .query(move |m| all_near(m, DRONE, tower, 80.0).first().copied())
            .await
            .flatten()
            .unwrap_or_else(|| panic!("{QUEST}: a drone"));
        open_on(&map, &mut c, drone, AMBUSH, haven, move |m| dead(m, drone)).await;
        assert!(
            until(&map, move |m| counted(m, g, QUEST)[0] == n + 1).await,
            "{QUEST}: the drone dead of an Ambush counts"
        );
        if debug() {
            eprintln!("{QUEST}: a drone dead of an Ambush");
        }
    }

    // The patrollers above: a Rupture punctures a lung, which costs 260
    // two seconds on (the aura's two seconds are one tick: its twenty
    // more are a player's combo points', and a creature casts it). The
    // rest is a fight.
    for n in 0..2u32 {
        let patroller = map
            .query(move |m| all_near(m, PATROLLER, tower, 80.0).first().copied())
            .await
            .flatten()
            .unwrap_or_else(|| panic!("{QUEST}: a patroller"));
        finish_on(&map, &mut c, patroller, RUPTURE, move |m| {
            has_aura(m, patroller, LUNG_PUNCTURE)
        })
        .await;
        let before = map.query(move |m| health(m, patroller).0).await.unwrap();
        assert!(
            until(&map, move |m| !has_aura(m, patroller, LUNG_PUNCTURE)).await,
            "{QUEST}: the puncture runs its time"
        );
        let after = map.query(move |m| health(m, patroller).0).await.unwrap();
        assert!(
            after == 0 || before >= after + 260,
            "{QUEST}: the puncture costs the patroller, {before} to {after}"
        );
        kill(&mut c, &map, patroller).await;
        assert!(
            until(&map, move |m| counted(m, g, QUEST)[2] == n + 1).await,
            "{QUEST}: the patroller counts"
        );
        if debug() {
            eprintln!("{QUEST}: a patroller punctured ({before} to {after}) and dead");
        }
    }

    // The lookouts higher up: an Eviscerate melts them to slush, easy to
    // finish.
    for n in 0..2u32 {
        let lookout = map
            .query(move |m| all_near(m, LOOKOUT, tower, 80.0).first().copied())
            .await
            .flatten()
            .unwrap_or_else(|| panic!("{QUEST}: a lookout"));
        let before = map.query(move |m| health(m, lookout).0).await.unwrap();
        finish_on(&map, &mut c, lookout, EVISCERATE, move |m| {
            has_aura(m, lookout, SLUSH)
        })
        .await;
        let after = map.query(move |m| health(m, lookout).0).await.unwrap();
        assert!(
            before >= after + 150,
            "{QUEST}: the slush costs the lookout, {before} to {after}"
        );
        kill(&mut c, &map, lookout).await;
        assert!(
            until(&map, move |m| counted(m, g, QUEST)[1] == n + 1).await,
            "{QUEST}: the lookout counts"
        );
    }

    // Gallywix at the top: an Ambush decimates him (800 of his own, less
    // what his armor takes off a physical blow: over half of it lands),
    // and the rest is a fight. His head is on his corpse.
    let gallywix = map
        .query(move |m| creature_near(m, GALLYWIX, tower, 100.0))
        .await
        .flatten()
        .expect("Grand Foreman Puzik Gallywix")
        .0;
    let full = map.query(move |m| health(m, gallywix).1).await.unwrap();
    open_on(&map, &mut c, gallywix, AMBUSH, haven, move |m| {
        has_aura(m, gallywix, DECIMATE)
    })
    .await;
    let left = map.query(move |m| health(m, gallywix).0).await.unwrap();
    assert!(
        left + 400 <= full,
        "{QUEST}: Gallywix decimated, {left} of {full}"
    );
    if debug() {
        eprintln!("{QUEST}: Gallywix decimated, {left} of {full}");
    }
    kill(&mut c, &map, gallywix).await;
    loot(&mut c, &map, gallywix, GALLYWIXS_HEAD).await;

    // His lockbox beside him, picked.
    let lockbox = map
        .query(move |m| object_near(m, GALLYWIXS_LOCKBOX, tower, 100.0))
        .await
        .flatten()
        .expect("Gallywix's Lockbox");
    put(&map, &mut c, beside(lockbox.1)).await;
    cast(&mut c, &map, PICK_LOCK, at_object(lockbox.0)).await;
    assert!(
        until_mut(&map, move |m| {
            finish_cast(m, g);
            m.players[&g].looting == Some(lockbox.0)
        })
        .await,
        "{QUEST}: the lockbox picked"
    );
    take_loot(&mut c, &map, lockbox.0, CACHE_OF_ZANZILS_MIXTURE).await;
    assert_eq!(
        map.query(move |m| (done(m, g, QUEST), counted(m, g, QUEST)))
            .await,
        Some((true, [2, 2, 2, 0])),
        "{QUEST}: all of it done"
    );

    turn_in(&realm, &mut c, SHENTHUL, QUEST).await;
}
