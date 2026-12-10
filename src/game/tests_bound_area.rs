//! The area a bind is to, and a player's own after a teleport. Seen in
//! peon's travel drill: of forty bots sent to Dolanaar's innkeeper by
//! `.go`, the first one or two were bound to the area they had come from
//! (Northshire Valley across the sea, Shadowglen up the road), not the
//! inn's. On the server a map's tiles are read off its thread
//! (`map/tiles.rs`), and the first to arrive where no one has been has its
//! zone and area asked while its tile is being read.
//!
//! The terrain's tiles here are made up, an area bit or a grid of them
//! each, and the readers are held (`tiles::hold_readers`) where a test says
//! when a tile comes in.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::data::{AreaInfo, CreatureSpawn, CreatureTemplate, GameData};
use crate::game::fields::*;
use crate::game::harness::{self, Client};
use crate::game::map::terrain::coordinates;
use crate::game::map::{Map, MapKey, grid, tiles};
use crate::game::tests_p3_combat::START;

/// A place: x, y and z.
type Place = (f32, f32, f32);

/// Innkeeper Farley in Goldshire's inn, a tile south and one west of where
/// a human starts; and Innkeeper Keldamyr in Dolanaar's, in Kalimdor.
const FARLEY: u32 = 295;
const GOLDSHIRE_INN: Place = (-9462.66, 16.1915, 57.0459);
const KELDAMYR: u32 = 6736;
const DOLANAAR_INN: Place = (9802.21, 982.608, 1313.98);
/// Thirty yards from the start, in its 50-yard cell and in the terrain's
/// next block of areas.
const NEAR: Place = (START.0 + 30.0, START.1, START.2);

const ELWYNN: u32 = 12;
const NORTHSHIRE: u32 = 9;
const GOLDSHIRE: u32 = 87;
const TELDRASSIL: u32 = 141;
const DOLANAAR: u32 = 186;
/// Their `area_bit` in `AreaTable.dbc`.
const NORTHSHIRE_BIT: u32 = 125;
const GOLDSHIRE_BIT: u32 = 548;
const DOLANAAR_BIT: u32 = 622;

const NPC_FLAG_INNKEEPER: u32 = 0x80;

/// The areas (two zones a continent: with one, a place no tile says
/// anything of would be in it), Keldamyr in his inn, and Farley at
/// `farley`.
fn data(farley: Place) -> GameData {
    let mut d = GameData::empty();
    for (id, map, zone, explore_bit, name) in [
        (ELWYNN, 0, 0, 126, "Elwynn Forest"),
        (NORTHSHIRE, 0, ELWYNN, NORTHSHIRE_BIT, "Northshire Valley"),
        (GOLDSHIRE, 0, ELWYNN, GOLDSHIRE_BIT, "Goldshire"),
        (1, 0, 0, 119, "Dun Morogh"),
        (TELDRASSIL, 1, 0, 220, "Teldrassil"),
        (DOLANAAR, 1, TELDRASSIL, DOLANAAR_BIT, "Dolanaar"),
        (148, 1, 0, 227, "Darkshore"),
    ] {
        d.areas.insert(
            id,
            AreaInfo {
                id,
                map,
                zone,
                explore_bit,
                flags: 64,
                level: 1,
                name: name.into(),
                team: 0,
            },
        );
    }
    for (entry, map, at) in [(FARLEY, 0, farley), (KELDAMYR, 1, DOLANAAR_INN)] {
        d.creature_templates.insert(
            entry,
            CreatureTemplate {
                entry,
                name: format!("Innkeeper {entry}"),
                display_ids: [903, 0, 0, 0],
                display_probabilities: [1, 0, 0, 0],
                level_min: 30,
                level_max: 30,
                faction: 35,
                npc_flags: NPC_FLAG_INNKEEPER,
                unit_class: 1,
                health_multiplier: 1.0,
                health_max: 500,
                ..Default::default()
            },
        );
        d.creature_spawns.insert(
            map,
            vec![CreatureSpawn {
                guid: entry,
                entries: vec![entry],
                map,
                x: at.0,
                y: at.1,
                z: at.2,
                respawn_min: 600,
                respawn_max: 600,
                ..Default::default()
            }],
        );
    }
    d
}

fn innkeeper(entry: u32) -> Guid {
    crate::game::guid::unit(entry, entry)
}

/// Two yards from an innkeeper at `at`.
fn by(at: Place) -> Place {
    (at.0 + 2.0, at.1, at.2)
}

/// A terrain tile (MaNGOS's z1.5, build 5875) that is nothing but its
/// `area` section: dry, so only its areas are kept.
fn tile(area: &[u8]) -> Vec<u8> {
    let mut b = b"MAPSz1.5".to_vec();
    for v in [5875, 44, area.len() as u32, 0, 0, 0, 0, 0, 0] {
        b.extend(u32::to_le_bytes(v));
    }
    b.extend(area);
    b
}

/// A tile that is one area all over.
fn one_area(bit: u32) -> Vec<u8> {
    let mut area = b"AREA".to_vec();
    area.extend(1u16.to_le_bytes());
    area.extend((bit as u16).to_le_bytes());
    tile(&area)
}

/// The block of a tile's sixteen a coordinate is in: eight of its 128
/// cells, 33 yards.
fn block(c: f32) -> usize {
    let cell = (128.0 * (32.0 - f64::from(c) / 533.333_333_333_333_4)).floor() as i64;
    (cell & 127) as usize / 8
}

/// A tile whose blocks are `bit` each, but the row of blocks `x` is in,
/// which is `other`.
fn two_areas(bit: u32, x: f32, other: u32) -> Vec<u8> {
    let mut area = b"AREA".to_vec();
    area.extend([0; 4]);
    for row in 0..16 {
        for _ in 0..16 {
            let bit = if row == block(x) { other } else { bit };
            area.extend((bit as u16).to_le_bytes());
        }
    }
    tile(&area)
}

/// A directory of terrain tiles: for each, the map and the tile `at` is in.
fn terrain(name: &str, tiles: &[(u32, Place, Vec<u8>)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("wvs-bound-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (map, at, bytes) in tiles {
        let (row, column) = coordinates(at.0, at.1);
        let file = format!("{map:04}{row:02}{column:02}.map");
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    dir
}

/// A realm on the tiles in `dir`, read off the map's thread as the server
/// reads them if `background`, with Farley at `farley`.
fn realm(dir: &std::path::Path, background: bool, farley: Place) -> Arc<Realm> {
    let mut cfg = harness::test_config();
    cfg.terrain_dir = Some(dir.to_owned());
    cfg.tiles_in_background = background;
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    Realm::new(cfg, store, startup, data(farley), None)
}

async fn on<T: Send + 'static>(
    realm: &Arc<Realm>,
    map: u32,
    f: impl FnOnce(&mut Map) -> T + Send + 'static,
) -> T {
    realm
        .maps
        .get(realm, MapKey::world(map))
        .query(f)
        .await
        .expect("the map answers")
}

/// Wait for what the Eastern Kingdoms' map says to be `want`.
async fn becomes<T: PartialEq + std::fmt::Debug + Send + 'static>(
    realm: &Arc<Realm>,
    what: &str,
    want: T,
    f: impl Fn(&mut Map) -> T + Send + Clone + 'static,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let got = on(realm, 0, f.clone()).await;
        if got == want {
            return;
        }
        assert!(Instant::now() < deadline, "{what}: {got:?}, not {want:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The zone and area the map has `g` in, and whether `bit` is explored.
fn place(m: &mut Map, g: Guid, bit: u32) -> (u32, u32, bool) {
    let p = &m.players[&g];
    let word = p
        .fields
        .get_u32(PLAYER_EXPLORED_ZONES_1 + (bit / 32) as u16);
    (p.zone, p.area, word & (1 << (bit % 32)) != 0)
}

/// A human in the world where one starts, known to be in Northshire
/// Valley: its tile in, and the client naming its zone as one does once it
/// is in the world.
async fn in_northshire(realm: &Arc<Realm>, a: &mut Client) -> Guid {
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    becomes(realm, "the start's tile", 1, |m| {
        m.terrain.as_ref().map_or(0, |t| t.tiles_read())
    })
    .await;
    a.send(CMSG_ZONEUPDATE {
        area: Area::ElwynnForest,
    })
    .await;
    becomes(realm, "at the start", (ELWYNN, NORTHSHIRE), move |m| {
        let (zone, area, _) = place(m, g, NORTHSHIRE_BIT);
        (zone, area)
    })
    .await;
    g
}

/// Sent to `to` on their map by `.go`, and there: the teleport
/// acknowledged.
async fn go(c: &mut Client, g: Guid, to: Place) {
    c.say(&format!(".go xyz {} {} {}", to.0, to.1, to.2)).await;
    c.wait_for("MSG_MOVE_TELEPORT_ACK", |m| match m {
        ServerOpcodeMessage::MSG_MOVE_TELEPORT_ACK(t) if t.guid == g => Some(()),
        _ => None,
    })
    .await;
    c.send(MSG_MOVE_TELEPORT_ACK_Client {
        guid: g,
        movement_counter: c.teleport_order(),
        time: Default::default(),
    })
    .await;
}

/// The innkeeper asked to bind, and the talk closed: the map has done what
/// it does of it at once.
async fn ask_to_bind(c: &mut Client, entry: u32) {
    c.sees(innkeeper(entry)).await;
    c.clear();
    c.send(CMSG_BINDER_ACTIVATE {
        guid: innkeeper(entry),
    })
    .await;
    c.wait_for("SMSG_GOSSIP_COMPLETE", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_GOSSIP_COMPLETE).then_some(())
    })
    .await;
}

/// The area a bind was told with, if one was: everything the map sent up
/// to now is here, an answer asked for after it being so.
async fn bound_already(c: &mut Client) -> Option<u32> {
    c.send(CMSG_PLAYED_TIME {}).await;
    c.wait_for("SMSG_PLAYED_TIME", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_PLAYED_TIME(_)).then_some(())
    })
    .await;
    c.backlog.iter().find_map(|m| match m {
        ServerOpcodeMessage::SMSG_PLAYERBOUND(b) => Some(b.area.as_int()),
        _ => None,
    })
}

/// Who bound them and to what area, as told (`SMSG_PLAYERBOUND`), and the
/// home's area (`SMSG_BINDPOINTUPDATE`).
async fn told_bound(c: &mut Client) -> (Guid, u32, u32) {
    let (binder, area) = c
        .wait_for("SMSG_PLAYERBOUND", |m| match m {
            ServerOpcodeMessage::SMSG_PLAYERBOUND(b) => Some((b.guid, b.area.as_int())),
            _ => None,
        })
        .await;
    let home = c
        .wait_for("SMSG_BINDPOINTUPDATE", |m| match m {
            ServerOpcodeMessage::SMSG_BINDPOINTUPDATE(b) => Some(b.area.as_int()),
            _ => None,
        })
        .await;
    (binder, area, home)
}

/// The drill's, up the road: in Northshire Valley, sent to an inn no one
/// has been near by `.go`, and binding there while the inn's tile is still
/// being read. The home is kept at once, where they stand; the area is told
/// once the tile is in, and is the inn's. Before, the bind was told at once
/// with the area they had come from, and so kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_bind_where_the_tile_is_being_read_waits_for_it_and_is_to_the_area_there() {
    let dir = terrain(
        "read",
        &[
            (0, START, one_area(NORTHSHIRE_BIT)),
            (0, GOLDSHIRE_INN, one_area(GOLDSHIRE_BIT)),
        ],
    );
    let realm = realm(&dir, true, GOLDSHIRE_INN);
    let mut a = Client::connect(&realm, "A");
    let g = in_northshire(&realm, &mut a).await;
    // No tile comes in from here on, until the readers are let go.
    let held = tiles::hold_readers();
    go(&mut a, g, by(GOLDSHIRE_INN)).await;
    ask_to_bind(&mut a, FARLEY).await;
    let (home, loading) = on(&realm, 0, move |m| {
        (
            m.players[&g].row.state.bind,
            m.terrain.as_ref().map_or(0, |t| t.tiles_loading()),
        )
    })
    .await;
    assert_eq!(loading, 1, "the inn's tile is being read");
    let home = home.expect("a home, kept at once");
    let stands = by(GOLDSHIRE_INN);
    assert!(
        (home.x - stands.0).abs() < 0.01 && (home.y - stands.1).abs() < 0.01,
        "{home:?}"
    );
    assert_eq!(
        bound_already(&mut a).await,
        None,
        "told an area while its tile is being read"
    );
    drop(held);
    assert_eq!(
        told_bound(&mut a).await,
        (innkeeper(FARLEY), GOLDSHIRE, GOLDSHIRE)
    );
    let kept = on(&realm, 0, move |m| m.players[&g].row.state.bind).await;
    assert_eq!(kept.map(|b| (b.map, b.zone)), Some((0, GOLDSHIRE)));
    let _ = std::fs::remove_dir_all(dir);
}

/// The drill's, across the sea: from Northshire Valley to Dolanaar's
/// innkeeper, a map no one is in. Bound there while the inn's tile is
/// being read, they are told once it is in, Dolanaar. Before, Northshire
/// Valley, an area of another continent.
#[tokio::test(flavor = "multi_thread")]
async fn a_bind_on_another_map_whose_tile_is_being_read_is_to_the_area_there() {
    let dir = terrain(
        "sea",
        &[
            (0, START, one_area(NORTHSHIRE_BIT)),
            (1, DOLANAAR_INN, one_area(DOLANAAR_BIT)),
        ],
    );
    let realm = realm(&dir, true, GOLDSHIRE_INN);
    let mut a = Client::connect(&realm, "A");
    let g = in_northshire(&realm, &mut a).await;
    let held = tiles::hold_readers();
    let to = by(DOLANAAR_INN);
    a.say(&format!(".go xyz {} {} {} 1", to.0, to.1, to.2))
        .await;
    a.wait_for("SMSG_NEW_WORLD", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_NEW_WORLD(_)).then_some(())
    })
    .await;
    a.send(MSG_MOVE_WORLDPORT_ACK {}).await;
    ask_to_bind(&mut a, KELDAMYR).await;
    assert_eq!(
        bound_already(&mut a).await,
        None,
        "told an area while its tile is being read"
    );
    drop(held);
    assert_eq!(
        told_bound(&mut a).await,
        (innkeeper(KELDAMYR), DOLANAAR, DOLANAAR)
    );
    let (kept, at) = on(&realm, 1, move |m| {
        let (zone, area, explored) = place(m, g, DOLANAAR_BIT);
        (m.players[&g].row.state.bind, (zone, area, explored))
    })
    .await;
    assert_eq!(kept.map(|b| (b.map, b.zone)), Some((1, DOLANAAR)));
    assert_eq!(at, (TELDRASSIL, DOLANAAR, true), "and they are in it");
    let _ = std::fs::remove_dir_all(dir);
}

/// One who leaves the map before the tile their bind waits for is in is
/// told of it as they go, with the area as far as it was known, and it is
/// kept: the tile comes in to the map they left.
#[tokio::test(flavor = "multi_thread")]
async fn a_bind_still_waiting_is_told_as_they_leave_the_map() {
    let dir = terrain(
        "leave",
        &[
            (0, START, one_area(NORTHSHIRE_BIT)),
            (0, GOLDSHIRE_INN, one_area(GOLDSHIRE_BIT)),
        ],
    );
    let realm = realm(&dir, true, GOLDSHIRE_INN);
    let mut a = Client::connect(&realm, "A");
    let g = in_northshire(&realm, &mut a).await;
    let held = tiles::hold_readers();
    go(&mut a, g, by(GOLDSHIRE_INN)).await;
    ask_to_bind(&mut a, FARLEY).await;
    assert_eq!(bound_already(&mut a).await, None);
    let to = by(DOLANAAR_INN);
    a.say(&format!(".go xyz {} {} {} 1", to.0, to.1, to.2))
        .await;
    a.wait_for("SMSG_NEW_WORLD", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_NEW_WORLD(_)).then_some(())
    })
    .await;
    assert_eq!(
        told_bound(&mut a).await,
        (innkeeper(FARLEY), NORTHSHIRE, NORTHSHIRE)
    );
    a.send(MSG_MOVE_WORLDPORT_ACK {}).await;
    a.sees(innkeeper(KELDAMYR)).await;
    let kept = on(&realm, 1, move |m| m.players[&g].row.state.bind).await;
    let stands = by(GOLDSHIRE_INN);
    assert!(
        kept.is_some_and(|b| b.map == 0 && (b.x - stands.0).abs() < 0.01),
        "{kept:?}"
    );
    drop(held);
    let _ = std::fs::remove_dir_all(dir);
}

/// The drill itself, on the real world as the server runs it: the navmesh
/// and the terrain read off the map's thread, the real innkeeper and his
/// Bind. A human from Northshire Valley, the first in Kalimdor, sent to
/// Innkeeper Keldamyr and binding at once, is bound to Dolanaar; and is in
/// it, of Teldrassil. Before, to Northshire Valley, whenever the bind came
/// before the inn's tile was in.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "extended"]
async fn the_first_sent_to_dolanaars_innkeeper_is_bound_to_dolanaar() {
    let db = harness::real_data("db");
    let (bake, tiles) = (harness::real_data("nav"), harness::real_data("terrain"));
    if !db.join("vmangos.sqlite").exists() || !bake.join("Kalimdor.map").exists() {
        return;
    }
    let mut cfg = harness::test_config();
    cfg.nav_dir = Some(bake);
    cfg.terrain_dir = Some(tiles);
    cfg.tiles_in_background = true;
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    let realm = Realm::new(cfg, store, startup, harness::load_real(&db), None);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    // The intro over, as a client's is: they see from where they stand.
    a.send(CMSG_COMPLETE_CINEMATIC {}).await;
    let to = by(DOLANAAR_INN);
    a.say(&format!(".go xyz {} {} {} 1", to.0, to.1, to.2))
        .await;
    a.wait_for("SMSG_NEW_WORLD", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_NEW_WORLD(_)).then_some(())
    })
    .await;
    a.send(MSG_MOVE_WORLDPORT_ACK {}).await;
    let keldamyr = on(&realm, 1, |m| {
        m.creatures
            .iter()
            .find(|(_, c)| c.entry == KELDAMYR)
            .map(|(_, c)| c.guid)
    })
    .await
    .expect("Innkeeper Keldamyr");
    a.sees(keldamyr).await;
    a.clear();
    a.send(CMSG_BINDER_ACTIVATE { guid: keldamyr }).await;
    assert_eq!(told_bound(&mut a).await, (keldamyr, DOLANAAR, DOLANAAR));
    let (kept, at) = on(&realm, 1, move |m| {
        let (zone, area, explored) = place(m, g, DOLANAAR_BIT);
        (m.players[&g].row.state.bind, (zone, area, explored))
    })
    .await;
    assert_eq!(kept.map(|b| (b.map, b.zone)), Some((1, DOLANAAR)));
    assert_eq!(at, (TELDRASSIL, DOLANAAR, true));
}

/// What else goes by a player's zone and area: the first to arrive where
/// no one has been (a login, a teleport's end) is in the zone and area
/// there, and has explored it, as soon as its tile is in, standing still.
/// Before, the zone and area asked while the tile was being read were none,
/// and theirs stayed what they were (none at a login, the place they came
/// from after a teleport) until they next crossed a cell.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_to_arrive_is_in_the_area_there_once_its_tile_is_in() {
    let dir = terrain(
        "first",
        &[
            (0, START, one_area(NORTHSHIRE_BIT)),
            (0, GOLDSHIRE_INN, one_area(GOLDSHIRE_BIT)),
        ],
    );
    let realm = realm(&dir, true, GOLDSHIRE_INN);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    becomes(
        &realm,
        "at the start",
        (ELWYNN, NORTHSHIRE, true),
        move |m| place(m, g, NORTHSHIRE_BIT),
    )
    .await;
    let held = tiles::hold_readers();
    go(&mut a, g, by(GOLDSHIRE_INN)).await;
    a.sees(innkeeper(FARLEY)).await;
    let (before, loading) = on(&realm, 0, move |m| {
        (
            place(m, g, GOLDSHIRE_BIT),
            m.terrain.as_ref().map_or(0, |t| t.tiles_loading()),
        )
    })
    .await;
    assert_eq!(loading, 1, "the inn's tile is being read");
    assert_eq!(before, (ELWYNN, NORTHSHIRE, false), "not known yet");
    drop(held);
    becomes(&realm, "at the inn", (ELWYNN, GOLDSHIRE, true), move |m| {
        place(m, g, GOLDSHIRE_BIT)
    })
    .await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A bind is to the area where they stand as they bind, not the one they
/// were in when their zone and area were last worked out (as they crossed
/// into their cell, 50 yards across): walked thirty yards within the cell
/// into Goldshire, they are bound to Goldshire. Before, to Northshire
/// Valley.
#[tokio::test]
async fn a_bind_is_to_the_area_where_they_stand_within_a_cell() {
    assert_eq!(
        grid::cell_of(START.0, START.1),
        grid::cell_of(NEAR.0, NEAR.1)
    );
    assert_ne!(block(START.0), block(NEAR.0));
    let dir = terrain(
        "cell",
        &[(0, START, two_areas(NORTHSHIRE_BIT, NEAR.0, GOLDSHIRE_BIT))],
    );
    let realm = realm(&dir, false, by(NEAR));
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    becomes(&realm, "at the start", (ELWYNN, NORTHSHIRE), move |m| {
        let (zone, area, _) = place(m, g, NORTHSHIRE_BIT);
        (zone, area)
    })
    .await;
    a.heartbeat(NEAR.0, NEAR.1, NEAR.2).await;
    ask_to_bind(&mut a, FARLEY).await;
    assert_eq!(
        told_bound(&mut a).await,
        (innkeeper(FARLEY), GOLDSHIRE, GOLDSHIRE)
    );
    let kept = on(&realm, 0, move |m| m.players[&g].row.state.bind).await;
    assert_eq!(kept.map(|b| (b.map, b.zone)), Some((0, GOLDSHIRE)));
    let _ = std::fs::remove_dir_all(dir);
}
