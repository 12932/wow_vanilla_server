//! Layer 1 of the fuzzing: what a client sends, as bytes, never panics the
//! server. Every opcode's reading (`conn::decode`, wow_messages behind a
//! catch, and the bodies wvs reads by hand), random and mutated from real
//! packets, and the hand-read opcodes through a live map.
//!
//! A panic caught (`supervisor::catch`, a map's own) is still a panic: it
//! costs a map its event or update step, and a client that can cause one
//! at will can cost every player on the map theirs. A panic hook counts
//! every panic, caught or not, on any thread: nextest runs each test in a
//! process of its own, so the count is the test's alone.
//!
//! Seeded and reproducible: a failure prints the seed and the input.
//! `FUZZ_SEED=<n>` replays a seed, `FUZZ_ITERS=<n>` multiplies the rounds
//! (`FUZZ_ITERS=1000 cargo nextest run --lib tests_fuzz` for a long run).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ClientOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::conn;
use crate::game::harness::{self, Client};

/// Panics since the hook went in, and the first one's message and place.
static PANICS: AtomicU64 = AtomicU64::new(0);
static FIRST: Mutex<Option<String>> = Mutex::new(None);

/// Count every panic from here on, caught or not. The first three are told
/// as usual (the test's own failure among them); the rest only counted, as
/// a fuzz run's thousands would drown the output. The first is kept to
/// report.
pub(crate) fn count_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let told = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let n = PANICS.fetch_add(1, Ordering::Relaxed);
            {
                let mut first = FIRST.lock().unwrap_or_else(|e| e.into_inner());
                if first.is_none() {
                    *first = Some(info.to_string());
                }
            }
            if n < 3 {
                told(info);
            }
        }));
    });
}

pub(crate) fn panics() -> u64 {
    PANICS.load(Ordering::Relaxed)
}

/// The seed: `FUZZ_SEED`, else a fresh one (printed, so a failure replays).
pub(crate) fn seed() -> u64 {
    let seed = std::env::var("FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| rand::rng().random());
    eprintln!("fuzz seed {seed} (FUZZ_SEED={seed} to replay)");
    seed
}

/// Rounds, times `FUZZ_ITERS`.
pub(crate) fn rounds(base: usize) -> usize {
    let times = std::env::var("FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1);
    base.saturating_mul(times.max(1))
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Fails the test, naming the input, if anything has panicked since `before`.
fn no_panic_since(before: u64, seed: u64, what: impl FnOnce() -> String) {
    if panics() > before {
        let first = FIRST.lock().unwrap_or_else(|e| e.into_inner()).clone();
        panic!(
            "{} panic(s) on {}; seed {seed}; first: {}",
            panics() - before,
            what(),
            first.unwrap_or_default()
        );
    }
}

/// A body's length, mostly short (where packets are), sometimes long.
fn length(rng: &mut StdRng) -> usize {
    match rng.random_range(0..10) {
        0..=5 => rng.random_range(0..24),
        6..=8 => rng.random_range(24..256),
        _ => rng.random_range(256..2048),
    }
}

fn random_body(rng: &mut StdRng) -> Vec<u8> {
    let mut b = vec![0u8; length(rng)];
    rng.fill(&mut b[..]);
    b
}

/// Values that sit at edges: counts, indices, lengths and floats.
const INTERESTING_U32: [u32; 12] = [
    0,
    1,
    2,
    0x7F,
    0x80,
    0xFF,
    0xFFFF,
    0x7FFF_FFFF,
    0x8000_0000,
    0xFFFF_FFFF,
    f32::NAN.to_bits(),
    f32::INFINITY.to_bits(),
];

/// `seed` changed a little, as a fuzzer changes a real packet: most of it
/// still reads, so the reading goes past the first fields.
fn mutate(rng: &mut StdRng, seed: &[u8]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..rng.random_range(1..=4) {
        match rng.random_range(0..8) {
            // A bit flipped.
            0 if !b.is_empty() => {
                let i = rng.random_range(0..b.len());
                b[i] ^= 1 << rng.random_range(0..8);
            }
            // A byte set to an edge.
            1 if !b.is_empty() => {
                let i = rng.random_range(0..b.len());
                b[i] = [0x00, 0x01, 0x7F, 0x80, 0xFF][rng.random_range(0..5)];
            }
            // Four bytes set to an edge value (a count, a length, a float).
            2 if b.len() >= 4 => {
                let i = rng.random_range(0..=b.len() - 4);
                let v = INTERESTING_U32[rng.random_range(0..INTERESTING_U32.len())];
                b[i..i + 4].copy_from_slice(&v.to_le_bytes());
            }
            // Cut short.
            3 if !b.is_empty() => {
                let n = rng.random_range(0..b.len());
                b.truncate(n);
            }
            // Bytes added at the end.
            4 => {
                for _ in 0..rng.random_range(1..64) {
                    b.push(rng.random());
                }
            }
            // A run of the packet repeated (a list's element, a string).
            5 if b.len() >= 2 => {
                let start = rng.random_range(0..b.len() - 1);
                let end = rng.random_range(start + 1..=b.len().min(start + 32));
                let run = b[start..end].to_vec();
                let at = rng.random_range(0..=b.len());
                for _ in 0..rng.random_range(1..8) {
                    b.splice(at..at, run.iter().copied());
                }
            }
            // A run taken out.
            6 if b.len() >= 2 => {
                let start = rng.random_range(0..b.len() - 1);
                let end = rng.random_range(start + 1..=b.len());
                b.drain(start..end);
            }
            // A string's terminator taken away, or one put in.
            _ => {
                if let Some(i) = b.iter().position(|c| *c == 0) {
                    b[i] = b'A';
                } else if !b.is_empty() {
                    let i = rng.random_range(0..b.len());
                    b[i] = 0;
                }
            }
        }
    }
    b
}

/// A client message as the wire has it: its opcode and body.
fn wire(m: impl Into<ClientOpcodeMessage>) -> (u32, Vec<u8>) {
    let mut b = Vec::new();
    m.into()
        .write_unencrypted_client(&mut b)
        .expect("a seed encodes");
    let opcode = u32::from_le_bytes([b[2], b[3], b[4], b[5]]);
    (opcode, b.split_off(6))
}

/// Real packets to change: movement, casting, chat, items, mail, auctions,
/// trade, loot, pets, groups. The ones with lists, strings, packed GUIDs
/// and optional parts, where reading by hand goes wrong.
fn seeds() -> Vec<(u32, Vec<u8>)> {
    let g = Guid::new(0xF130_0000_1234_0001);
    let me = Guid::new(7);
    let info = MovementInfo {
        flags: MovementInfo_MovementFlags::new_forward(),
        timestamp: 1234,
        position: Vector3d {
            x: -8949.95,
            y: -132.49,
            z: 83.53,
        },
        orientation: 1.5,
        fall_time: 0,
    };
    let jumping = MovementInfo {
        flags: MovementInfo_MovementFlags::new_jumping(MovementInfo_MovementFlags_Jumping {
            z_speed: -7.96,
            cos_angle: 1.0,
            sin_angle: 0.0,
            xy_speed: 7.0,
        }),
        fall_time: 300,
        ..info
    };
    vec![
        wire(MSG_MOVE_HEARTBEAT_Client { info }),
        wire(MSG_MOVE_JUMP_Client { info: jumping }),
        wire(MSG_MOVE_TELEPORT_ACK_Client {
            guid: me,
            movement_counter: 3,
            time: Duration::from_millis(1234),
        }),
        wire(CMSG_CAST_SPELL {
            spell: 133,
            targets: SpellCastTargets::default(),
        }),
        wire(CMSG_MESSAGECHAT {
            chat_type: CMSG_MESSAGECHAT_ChatType::Channel {
                channel: "General".into(),
            },
            language: Language::Common,
            message: "hello there".into(),
        }),
        wire(CMSG_SWAP_ITEM {
            destination_bag: 255,
            destionation_slot: 23,
            source_bag: 255,
            source_slot: 24,
        }),
        wire(CMSG_AUTOEQUIP_ITEM {
            source_bag: 255,
            source_slot: 23,
        }),
        wire(CMSG_SEND_MAIL {
            mailbox: g,
            receiver: "Bob".into(),
            subject: "a gift".into(),
            body: "for you".into(),
            unknown1: 0,
            unknown2: 0,
            item: Guid::new(0x4000_0000_0000_0042),
            money: Gold::new(100),
            cash_on_delivery_amount: 0,
            unknown3: 0,
            unknown4: 0,
        }),
        wire(CMSG_AUCTION_SELL_ITEM {
            auctioneer: g,
            item: Guid::new(0x4000_0000_0000_0042),
            starting_bid: 100,
            buyout: 1_000,
            auction_duration_in_minutes: 120,
        }),
        wire(CMSG_SET_TRADE_ITEM {
            trade_slot: 0,
            bag: 255,
            slot: 23,
        }),
        wire(CMSG_LOOT { guid: g }),
        wire(CMSG_PET_ACTION {
            pet: g,
            data: 0x0700_0001,
            target: me,
        }),
        wire(CMSG_GROUP_INVITE { name: "Bob".into() }),
        wire(CMSG_NAME_QUERY { guid: me }),
    ]
}

/// The count sees a panic the server caught (`supervisor::catch`, as
/// `conn::decode` wraps wow_messages): else every test here passes blind.
#[test]
fn the_count_sees_a_caught_panic() {
    count_panics();
    let before = panics();
    let caught = crate::game::supervisor::catch(|| panic!("a test's panic"));
    assert!(caught.is_err());
    assert_eq!(panics(), before + 1, "the caught panic counted");
}

/// Random bodies for every opcode 1.12 has (and the ones past them): the
/// reading never panics, whatever the body.
#[test]
fn any_body_of_any_opcode_reads_without_a_panic() {
    count_panics();
    let seed = seed();
    let mut rng = StdRng::seed_from_u64(seed);
    let before = panics();
    for _ in 0..rounds(48) {
        for opcode in 0..0x400u32 {
            let body = random_body(&mut rng);
            let _ = conn::decode(opcode, body.clone());
            no_panic_since(before, seed, || {
                format!("opcode 0x{opcode:03X}, body {}", hex(&body))
            });
        }
    }
    // Opcodes no client has.
    for _ in 0..rounds(2_000) {
        let opcode: u32 = rng.random();
        let body = random_body(&mut rng);
        let _ = conn::decode(opcode, body.clone());
        no_panic_since(before, seed, || {
            format!("opcode 0x{opcode:X}, body {}", hex(&body))
        });
    }
}

/// Real packets changed a little (bits flipped, cut short, lengthened,
/// edge values in their counts and floats): the reading never panics.
#[test]
fn a_real_packet_changed_reads_without_a_panic() {
    count_panics();
    let seed = seed();
    let mut rng = StdRng::seed_from_u64(seed);
    let before = panics();
    let seeds = seeds();
    for (opcode, body) in &seeds {
        assert!(
            matches!(conn::decode(*opcode, body.clone()), Ok(Some(_))),
            "seed 0x{opcode:03X} reads as it is"
        );
    }
    for _ in 0..rounds(6_000) {
        for (opcode, body) in &seeds {
            let changed = mutate(&mut rng, body);
            let _ = conn::decode(*opcode, changed.clone());
            no_panic_since(before, seed, || {
                format!("opcode 0x{opcode:03X}, body {}", hex(&changed))
            });
        }
    }
}

/// The bodies wvs reads by hand (the account data's zlib, a GM survey's
/// answers), random and from real ones changed: never a panic, and an
/// account cache never inflates past the client's largest.
#[test]
fn the_bodies_read_by_hand_never_panic() {
    use std::io::Write;
    count_panics();
    let seed = seed();
    let mut rng = StdRng::seed_from_u64(seed);
    let before = panics();

    let account = |data: &[u8], said: u32| {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(data).unwrap();
        let mut b = 4u32.to_le_bytes().to_vec();
        b.extend_from_slice(&said.to_le_bytes());
        b.extend_from_slice(&z.finish().unwrap());
        b
    };
    let caches = [
        account(b"SET uiScale \"1\"\n", 16),
        account(&[], 0),
        // A bomb: 4 MB of zeros, said to be 16 bytes.
        account(&vec![0u8; 4 << 20], 16),
        // And said to be the largest.
        account(&vec![0u8; 4 << 20], 0xFFFF),
    ];
    let mut survey = 7u32.to_le_bytes().to_vec();
    for q in 1..=3u32 {
        survey.extend_from_slice(&q.to_le_bytes());
        survey.push(4);
        survey.extend_from_slice(b"fine\0");
    }
    survey.extend_from_slice(&0u32.to_le_bytes());
    survey.extend_from_slice(b"a comment\0");
    assert!(crate::game::map::tickets::parse_survey(&survey).is_some());
    assert!(crate::game::map::account_data::parse_update(&caches[0]).is_some());

    for _ in 0..rounds(20_000) {
        let body = match rng.random_range(0..3) {
            0 => random_body(&mut rng),
            1 => {
                let which = rng.random_range(0..caches.len());
                mutate(&mut rng, &caches[which])
            }
            _ => mutate(&mut rng, &survey),
        };
        if let Some((_, data)) = crate::game::map::account_data::parse_update(&body) {
            assert!(
                data.len() <= 0xFFFF,
                "a cache inflated to {} bytes; seed {seed}, body {}",
                data.len(),
                hex(&body)
            );
        }
        let _ = crate::game::map::tickets::parse_survey(&body);
        no_panic_since(before, seed, || format!("hand-read body {}", hex(&body)));
    }
}

/// The fuzz's realm: its players aren't GMs (a GM skips checks a hostile
/// client meets), and its packet rate is one no test reaches. The flood
/// guard (`[network] max_packets_per_sec`) disconnects a client sending
/// as fast as a fuzz does, rightly, and that isn't what is tested here.
pub(crate) fn fuzz_realm() -> std::sync::Arc<crate::game::Realm> {
    fuzz_realm_on(crate::game::data::GameData::empty())
}

/// [`fuzz_realm`], on the world `data`.
pub(crate) fn fuzz_realm_on(
    data: crate::game::data::GameData,
) -> std::sync::Arc<crate::game::Realm> {
    let mut cfg = harness::test_config();
    cfg.everyone_gm = false;
    cfg.max_packets_per_sec = 1_000_000;
    // The real logout (the harness's is at once): a logout asked is a
    // logout waited on, and may be cancelled, not a session ended.
    cfg.logout_delay = Duration::from_secs(20);
    let (store, startup) = crate::game::store::Store::open(":memory:").expect("a store");
    crate::game::Realm::new(cfg, store, startup, data, None)
}

/// Whether `c`'s session and map still answer it, and if not, why: a name
/// query asked and its answer waited for, then the registry and the map
/// asked directly.
async fn answering(
    realm: &std::sync::Arc<crate::game::Realm>,
    c: &mut Client,
    g: Guid,
) -> Result<(), String> {
    c.send(CMSG_NAME_QUERY { guid: g }).await;
    let answered = c
        .gets(Duration::from_secs(5), |m| {
            matches!(
                m,
                wow_world_messages::vanilla::opcodes::ServerOpcodeMessage::SMSG_NAME_QUERY_RESPONSE(
                    _
                )
            )
            .then_some(())
        })
        .await;
    c.clear();
    if answered.is_some() {
        return Ok(());
    }
    let Some(online) = realm.registry.online(g) else {
        return Err("the player is no longer online (the session ended)".into());
    };
    let map = online.map();
    let map_answers = tokio::time::timeout(Duration::from_secs(5), map.query(|_| ()))
        .await
        .is_ok();
    Err(format!(
        "no name query answer in 5 s; still online; the map answers a query: {map_answers}"
    ))
}

/// The opcodes a map reads by hand (the factions' at war, inactive and
/// watched, the account data, the GM survey), random and edge bodies from
/// a player in the world: no panic, and the map goes on answering.
#[tokio::test]
async fn the_opcodes_read_by_hand_never_panic_a_map() {
    count_panics();
    let seed = seed();
    let mut rng = StdRng::seed_from_u64(seed);
    let realm = fuzz_realm();
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    let before = panics();
    let mut sent: Vec<(u16, Vec<u8>)> = Vec::new();
    let last = |sent: &[(u16, Vec<u8>)]| -> Vec<String> {
        sent.iter()
            .rev()
            .take(25)
            .map(|(o, b)| format!("0x{o:03X}:{}", hex(b)))
            .collect()
    };
    for round in 0..rounds(300) {
        let opcode = conn::RAW_OPCODES[rng.random_range(0..conn::RAW_OPCODES.len())] as u16;
        let mut body = random_body(&mut rng);
        // Short bodies with an edge value up front: the faction index, the
        // cache's kind, the survey's id.
        if rng.random_range(0..3) == 0 {
            let v = INTERESTING_U32[rng.random_range(0..INTERESTING_U32.len())];
            body = v.to_le_bytes().to_vec();
            body.push(rng.random());
            body.extend_from_slice(&rng.random::<u32>().to_le_bytes());
        }
        a.send_raw(opcode, &body).await;
        sent.push((opcode, body));
        // Every so often (and at the end), the map is still answering.
        if round % 25 == 24
            && let Err(why) = answering(&realm, &mut a, g).await
        {
            panic!(
                "round {round}: {why}; seed {seed}; the last 25 sent (newest first): {:?}",
                last(&sent)
            );
        }
    }
    if let Err(why) = answering(&realm, &mut a, g).await {
        panic!("at the end: {why}; seed {seed}");
    }
    no_panic_since(before, seed, || {
        format!(
            "raw opcodes, the last 25 sent (newest first): {:?}",
            last(&sent)
        )
    });
}
