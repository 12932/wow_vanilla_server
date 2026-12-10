//! Travelling past the starting areas: the boats' and zeppelins' clock and
//! their schedule.

use std::time::{Duration, Instant};

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::data::GameData;
use crate::game::data::npc::TaxiPathNode;
use crate::game::data::{GameObjectTemplate, TransportRoute};
use crate::game::fields::*;
use crate::game::harness::{self, Client};
use crate::game::tests_p3_combat::START;
use crate::game::tests_p3_entity::on;
use crate::game::transports::{self, Route};

/// The speed the bots' runs are at.
const SPEED: f64 = 25.0;

/// A ship of `entry` over `nodes`, at `speed` yards a second.
fn ship(
    d: &mut GameData,
    entry: u32,
    path: u32,
    speed: u32,
    period: u32,
    nodes: Vec<TaxiPathNode>,
) {
    let mut data = [0u32; 24];
    data[0] = path;
    data[1] = speed;
    data[2] = speed;
    d.gameobject_templates.insert(
        entry,
        GameObjectTemplate {
            entry,
            kind: 15,
            display_id: 3015,
            name: format!("Ship {entry}"),
            size: 1.0,
            data,
            ..Default::default()
        },
    );
    d.transports.push(TransportRoute {
        entry,
        name: format!("Route {entry}"),
        period,
    });
    d.npc.taxi_path_nodes.insert(path, nodes);
}

fn node(map: u32, x: f32, y: f32) -> TaxiPathNode {
    TaxiPathNode {
        map,
        x,
        y,
        z: START.2,
        flags: 0,
        delay: 0,
    }
}

const FERRY: u32 = 9_997;
const PACKET: u32 = 9_996;
/// The packet's round: half a minute.
const ROUND: u32 = 30_000;

/// Two ships. The ferry sails 3,000 yards along x on the Eastern Kingdoms
/// at 3 yards a second and comes round to its start: a round of a quarter
/// of an hour and more, each place on it passed once. The packet sails 100
/// yards there in some ten seconds, crosses to Kalimdor, and comes back
/// each half minute.
fn ships() -> GameData {
    let mut d = crate::game::tests_p3_combat::data();
    let along = (0..8)
        .map(|i| node(0, START.0 + 600.0 * i as f32, START.1))
        .collect();
    ship(&mut d, FERRY, 79, 3, 0, along);
    ship(
        &mut d,
        PACKET,
        80,
        10,
        ROUND,
        vec![
            node(0, START.0, START.1 + 50.0),
            node(0, START.0 + 30.0, START.1 + 50.0),
            node(0, START.0 + 60.0, START.1 + 50.0),
            node(0, START.0 + 100.0, START.1 + 50.0),
            node(1, 990.0, 1000.0),
            node(1, 1000.0, 1000.0),
            node(1, 1010.0, 1000.0),
            node(1, 1020.0, 1000.0),
        ],
    );
    d
}

fn guid_of(entry: u32) -> Guid {
    crate::game::guid::make(crate::game::guid::HighGuid::MoTransport, 0, entry)
}

/// The path time in `ship`'s create, if `m` has one.
fn path_time_in(m: &ServerOpcodeMessage, ship: Guid) -> Option<u32> {
    let objects = match m {
        ServerOpcodeMessage::SMSG_UPDATE_OBJECT(u) => &u.objects,
        ServerOpcodeMessage::SMSG_COMPRESSED_UPDATE_OBJECT(u) => &u.objects,
        _ => return None,
    };
    objects.iter().find_map(|o| match &o.update_type {
        Object_UpdateType::CreateObject {
            guid3, movement2, ..
        }
        | Object_UpdateType::CreateObject2 {
            guid3, movement2, ..
        } if *guid3 == ship => movement2
            .update_flag
            .get_transport()
            .map(|t| t.transport_progress_in_ms),
        _ => None,
    })
}

/// The machine's instants the transports' clock began between, a call
/// apart: what the world's milliseconds are reckoned from here, by the
/// machine's clock alone.
#[derive(Clone, Copy)]
struct Began(Instant, Instant);

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

impl Began {
    /// The transports' clock, begun now.
    fn now() -> Self {
        assert!(
            crate::clock::start_at(SPEED),
            "the clock was looked at before the test set its speed"
        );
        let before = Instant::now();
        crate::game::world_ms();
        Self(before, Instant::now())
    }

    /// The least and the most the world's clock counts at the machine's
    /// `at`: the machine's milliseconds since it began, times the speed.
    fn least(self, at: Instant) -> f64 {
        ms(at.saturating_duration_since(self.1)) * SPEED - 1.0
    }

    fn most(self, at: Instant) -> f64 {
        ms(at.saturating_duration_since(self.0)) * SPEED + 1.0
    }
}

/// The world sped up, and ten seconds of it gone by: the machine's
/// milliseconds since the start are a 25th of the world's, and by now far
/// from them.
async fn sped_up() -> Began {
    let began = Began::now();
    tokio::time::sleep(Duration::from_millis(400)).await;
    began
}

/// The transports' clock is the world's: at 25 times real time it counts
/// 25 milliseconds for each of the machine's, so a ship is round in a 25th
/// of the time; `.server info`'s uptime stays the machine's.
#[test]
fn the_transports_clock_goes_at_the_worlds_speed() {
    let began = Began::now();
    let r0 = Instant::now();
    let (a, up) = (crate::game::world_ms(), crate::game::uptime_ms());
    let r1 = Instant::now();
    std::thread::sleep(Duration::from_millis(80));
    let r2 = Instant::now();
    let (b, up_then) = (crate::game::world_ms(), crate::game::uptime_ms());
    let r3 = Instant::now();
    // Between what the machine's clock says went by at the least and at
    // the most, times the speed.
    let went = f64::from(b - a);
    let (least, most) = (ms(r2 - r1) * SPEED - 1.0, ms(r3 - r0) * SPEED + 1.0);
    assert!(
        (least..=most).contains(&went),
        "{went} ms of the world's in {least} to {most}"
    );
    assert!(
        (began.least(r2)..=began.most(r3)).contains(&f64::from(b)),
        "{b} ms since it began"
    );
    let up = f64::from(up_then - up);
    assert!(
        (ms(r2 - r1) - 1.0..=ms(r3 - r0) + 1.0).contains(&up),
        "the uptime is the machine's: {up} ms"
    );
    // A round of the ferry's is a round of the world's time: a 25th of it
    // on the machine's clock.
    let routes = transports::routes_in(&ships());
    let ferry: &Route = routes.iter().find(|r| r.entry == FERRY).expect("the ferry");
    assert_eq!(
        ferry.pose_at(a),
        ferry.pose_at(a.wrapping_add(ferry.period))
    );
    let round = Duration::from_millis(u64::from(ferry.period));
    assert_eq!(crate::clock::real(round), round.div_f64(SPEED));
}

/// A ship's create tells its path's time by the world's clock, and the
/// server has the ship where that time puts it: with the world at 25
/// times real time, the ferry's create tells 25 milliseconds for each of
/// the machine's since the start, and one aboard is carried to where its
/// round is by those. Before, both were the machine's milliseconds: the
/// ferry had gone a 25th as far.
#[tokio::test]
async fn a_ship_sails_and_tells_its_time_by_the_worlds_clock() {
    let began = sped_up().await;
    let realm = harness::realm_with(ships());
    let route = transports::route_of(&realm, FERRY)
        .expect("its route")
        .clone();
    let ferry = guid_of(FERRY);
    let before = Instant::now();
    let mut a = Client::connect(&realm, "A");
    let ga = a.enter("Alice", Race::Human, Class::Warrior).await;
    let told = a
        .wait_for("the ferry's create", |m| path_time_in(m, ferry))
        .await;
    let (least, most) = (began.least(before), began.most(Instant::now()));
    assert!(
        (least..=most).contains(&f64::from(told)),
        "its path's time is the world's: {told}, of {least} to {most}"
    );
    let map = realm.registry.online(ga).unwrap().map();
    let round = on(&map, move |m| {
        m.gameobject(ferry)
            .map(|go| go.fields.get_u32(GAMEOBJECT_LEVEL))
    })
    .await;
    assert_eq!(round, Some(route.period), "and its round's length with it");
    // Aboard, a yard off its middle.
    let deck = Vector3d {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    let (world, o) = transports::passenger_world(deck, 0.0, &route.pose_at(told));
    a.send(MSG_MOVE_HEARTBEAT_Client {
        info: MovementInfo {
            flags: MovementInfo_MovementFlags::empty().set_on_transport(
                MovementInfo_MovementFlags_OnTransport {
                    transport: TransportInfo {
                        guid: ferry,
                        position: deck,
                        orientation: 0.0,
                    },
                },
            ),
            timestamp: 0,
            position: world,
            orientation: o,
            fall_time: 0,
        },
    })
    .await;
    // She is carried to where the ferry is at a moment of the world's clock
    // within two seconds of its now (the ships are moved four times a
    // second). The machine's milliseconds are ten seconds and more behind,
    // and fall further behind.
    const WITHIN: u32 = 2_000;
    let deadline = tokio::time::Instant::now() + harness::WAIT;
    loop {
        let at = on(&map, move |m| m.players[&ga].position()).await;
        let now = began.most(Instant::now()) as u32;
        let carried = (now.saturating_sub(WITHIN)..=now).step_by(10).any(|t| {
            let (there, _) = transports::passenger_world(deck, 0.0, &route.pose_at(t));
            (there.x - at.x).abs() < 0.05 && (there.y - at.y).abs() < 0.05
        });
        if carried {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "never where the ferry is by the world's clock: {at:?} at {now}, the ferry at {:?}",
            route.pose_at(now)
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// A ship's round is a round of the world's time: with the world at 25
/// times real time, the packet (half a minute a round) comes back from
/// Kalimdor every 1.2 seconds of the machine's, and each of its creates
/// tells a path's time a round on from the last. Before, it came back
/// every half minute of the machine's, twelve and a half minutes of the
/// world's.
#[tokio::test]
async fn a_ships_round_takes_its_share_of_the_machines_time() {
    sped_up().await;
    let realm = harness::realm_with(ships());
    let packet = guid_of(PACKET);
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    let began = Instant::now();
    // As she comes into the world, or as it first comes back; then twice
    // more as it comes back.
    let mut told = Vec::new();
    for _ in 0..3 {
        told.push(
            a.wait_for("the packet's create", |m| path_time_in(m, packet))
                .await,
        );
    }
    let took = began.elapsed();
    // A create comes as the packet arrives, at the same moment of its
    // round but for the quarter second between two looks at the ships and
    // the map's own lateness; the first may have come anywhere in its
    // stretch on this map, some ten seconds.
    for (i, pair) in told.windows(2).enumerate() {
        let apart = pair[1].wrapping_sub(pair[0]);
        assert!(
            (ROUND / 2..=ROUND * 3 / 2).contains(&apart),
            "create {} came {apart} ms of the world's after the last: {told:?}",
            i + 1
        );
    }
    // Two rounds are 2.4 seconds of the machine's; a minute, had the ship
    // kept the machine's time.
    assert!(
        took < Duration::from_millis(u64::from(ROUND)).mul_f64(2.0 * 4.0 / SPEED),
        "two rounds took {took:?}"
    );
}

const LINER: u32 = 9_995;

/// A liner that stops: ten seconds at a dock on the Eastern Kingdoms, five
/// at one on Kalimdor, and round as long as its path takes.
fn liner() -> GameData {
    let mut d = crate::game::tests_p3_combat::data();
    let dock = |map, x, y, delay| TaxiPathNode {
        flags: 2,
        delay,
        ..node(map, x, y)
    };
    ship(
        &mut d,
        LINER,
        81,
        10,
        0,
        vec![
            node(0, START.0, START.1 + 50.0),
            dock(0, START.0 + 100.0, START.1 + 50.0, 10),
            node(0, START.0 + 200.0, START.1 + 50.0),
            node(0, START.0 + 300.0, START.1 + 50.0),
            node(1, 900.0, 1000.0),
            dock(1, 1000.0, 1000.0, 5),
            node(1, 1100.0, 1000.0),
            node(1, 1200.0, 1000.0),
        ],
    );
    d
}

/// The `n` numbers after the word `key` in a schedule's line.
fn numbers<const N: usize>(line: &str, key: &str) -> [f64; N] {
    let words: Vec<&str> = line.split(' ').collect();
    let at = words
        .iter()
        .position(|w| *w == key)
        .unwrap_or_else(|| panic!("no {key} in {line:?}"));
    std::array::from_fn(|i| {
        words[at + 1 + i]
            .parse()
            .unwrap_or_else(|_| panic!("{key} in {line:?}"))
    })
}

fn number(line: &str, key: &str) -> u32 {
    let [n] = numbers::<1>(line, key);
    n as u32
}

/// A stop's line of `route`'s schedule against the stop itself, and its
/// times against where the route has the ship at them: docked there from
/// `arrive` until `depart`, under way a millisecond either side.
fn is_the_stop(line: &str, route: &Route, f: &transports::Keyframe, offset: Option<Vector3d>) {
    assert!(
        line.starts_with(&format!("Stop {} map {} at ", route.entry, f.map)),
        "{line}"
    );
    let [x, y, z] = numbers::<3>(line, "at");
    let (fx, fy, fz) = f.position;
    let close = |a: f64, b: f32| (a - f64::from(b)).abs() < 0.006;
    assert!(close(x, fx) && close(y, fy) && close(z, fz), "{line}");
    let [facing] = numbers::<1>(line, "facing");
    assert!((facing - f64::from(f.orientation)).abs() < 0.0001, "{line}");
    let (arrive, depart) = (number(line, "arrive"), number(line, "depart"));
    assert_eq!((arrive, depart), (f.arrive_ms, f.depart_ms), "{line}");
    for t in [arrive, depart - 1] {
        let pose = route.pose_at(t);
        assert!(!pose.moving && pose.map == f.map, "{t}: {pose:?}");
        assert!(
            close(x, pose.position.x) && close(y, pose.position.y),
            "{t}: {pose:?}"
        );
    }
    for t in [arrive + route.period - 1, depart] {
        assert!(route.pose_at(t).moving, "under way at {t}");
    }
    match offset {
        Some(d) => {
            let docked = transports::Pose {
                map: f.map,
                position: Vector3d {
                    x: fx,
                    y: fy,
                    z: fz,
                },
                orientation: f.orientation,
                moving: false,
            };
            let (at, _) = transports::passenger_world(d, 0.0, &docked);
            let [x, y, z] = numbers::<3>(line, "deck");
            assert!(close(x, at.x) && close(y, at.y) && close(z, at.z), "{line}");
            assert!(close(z, fz + d.z), "{line}");
        }
        None => assert!(!line.contains(" deck "), "{line}"),
    }
}

/// `.debug transport schedule` (decision 114): a ship's round as a bot at a
/// dock asks for it. Its now is the world's clock into the round (25
/// milliseconds for each of the machine's here), and each stop's line has
/// where the ship docks, when in the round it comes and goes, and where on
/// it a passenger may stand: the wait until it next docks is
/// `(arrive + period - now) % period` of the world's milliseconds.
#[tokio::test]
async fn a_ships_schedule_tells_its_round_and_when_it_docks() {
    let began = sped_up().await;
    let realm = harness::realm_with(liner());
    let route = transports::route_of(&realm, LINER)
        .expect("its route")
        .clone();
    let stops: Vec<&transports::Keyframe> = route.frames.iter().filter(|f| f.stop).collect();
    assert_eq!(
        stops.iter().map(|f| f.map).collect::<Vec<_>>(),
        [0, 1],
        "a dock on each side"
    );
    let offset = transports::deck(transports::BOAT_DISPLAY);
    assert!(offset.is_some(), "a boat's deck is known");
    let mut a = Client::connect(&realm, "A");
    a.enter("Alice", Race::Human, Class::Warrior).await;
    // The ships that pass this map, or the one asked for.
    for ask in [
        ".debug transport schedule".to_owned(),
        format!(".debug transport schedule {LINER}"),
    ] {
        a.clear();
        let before = Instant::now();
        a.say(&ask).await;
        let ship = a.system_message(&format!("Transport {LINER} ")).await;
        let after = Instant::now();
        assert!(ship.ends_with(&format!(" name Route {LINER}")), "{ship}");
        let (period, now) = (number(&ship, "period"), number(&ship, "now"));
        assert_eq!(period, route.period);
        // Into the round by the world's clock, reckoned from the machine's.
        let (least, most) = (began.least(before), began.most(after));
        let late = (f64::from(now) - least).rem_euclid(f64::from(period));
        assert!(
            late <= most - least,
            "now {now} of a round of {period}: the world's clock is at {least} to {most}"
        );
        let pose = route.pose_at(now);
        assert_eq!(number(&ship, "map"), pose.map, "{ship}");
        let docked = stops
            .iter()
            .any(|f| f.arrive_ms <= now && now < f.depart_ms);
        assert_eq!(docked, !pose.moving);
        assert!(
            ship.contains(if docked { " docked " } else { " moving " }),
            "{ship}"
        );
        let d = offset.unwrap();
        assert_eq!(
            numbers::<3>(&ship, "offset"),
            [f64::from(d.x), f64::from(d.y), f64::from(d.z)].map(|v| (v * 100.0).round() / 100.0),
            "{ship}"
        );
        for f in &stops {
            let line = a
                .system_message(&format!("Stop {LINER} map {} ", f.map))
                .await;
            is_the_stop(&line, &route, f, offset);
            // The wait the contract gives: docked there after it, not before.
            let wait = (number(&line, "arrive") + period - now) % period;
            let then = route.pose_at(now + wait);
            assert!(!then.moving && then.map == f.map, "{then:?}");
            if wait > 0 {
                let before = route.pose_at(now + wait - 1);
                assert!(before.moving || before.map != f.map, "{before:?}");
            }
        }
    }
    a.say(".debug transport schedule 1").await;
    a.system_message("No such transport.").await;
    a.say(".debug transport schedule 1 2").await;
    a.system_message("Use: .debug transport schedule [entry]")
        .await;
}

/// The five ships a bot rides on the real data (the boats of Menethil,
/// Rut'theran and Booty Bay, the zeppelins of Durotar): each one's schedule
/// has its round and its two docks as the inventory read them from the
/// keyframes, a minute at each; its deck's spot is floor in the ship's own
/// model as the bake has it, with three yards clear over it; and at each
/// dock the pier's end is within 16 yards of that spot, at its height.
#[test]
#[ignore = "extended"]
fn the_five_ships_schedules_tell_their_docks_and_their_decks_are_floors() {
    type Dock = (u32, f32, f32, f32, f32);
    // Entry, round (ms), and each dock: map, x, y, arrival and departure
    // (seconds into the round).
    const SHIPS: [(u32, u32, [Dock; 2]); 5] = [
        // Menethil Harbor and Auberdine.
        (
            176_310,
            295_579,
            [
                (0, -3709.5, -575.1, 43.5, 103.5),
                (1, 6406.2, 823.1, 199.6, 259.6),
            ],
        ),
        // Rut'theran Village and Auberdine.
        (
            176_244,
            316_251,
            [
                (1, 8533.7, 1025.1, 41.9, 101.9),
                (1, 6594.4, 759.8, 206.4, 266.4),
            ],
        ),
        // Ratchet and Booty Bay.
        (
            20_808,
            350_818,
            [
                (1, -1005.6, -3841.6, 66.8, 126.8),
                (0, -14277.7, 582.9, 233.6, 293.6),
            ],
        ),
        // Durotar and Tirisfal Glades.
        (
            164_871,
            356_284,
            [
                (1, 1318.1, -4658.0, 49.8, 109.8),
                (0, 2062.4, 293.0, 240.6, 300.6),
            ],
        ),
        // Grom'gol and Durotar.
        (
            175_080,
            303_463,
            [
                (0, -12464.0, 231.6, 38.6, 98.6),
                (1, 1360.9, -4631.3, 203.5, 263.5),
            ],
        ),
    ];
    let Some(data) = crate::game::data::load::real_data() else {
        return;
    };
    let routes = transports::routes_in(data);
    let displays = [transports::BOAT_DISPLAY, transports::ZEPPELIN_DISPLAY];
    let dir = harness::real_data("nav");
    let models = crate::game::map::obstacles::read(&dir, displays);
    let mut navs = ["Azeroth", "Kalimdor"].map(|name| crate::game::map::nav::Nav::open(&dir, name));
    for (entry, period, docks) in SHIPS {
        let route = routes
            .iter()
            .find(|r| r.entry == entry)
            .unwrap_or_else(|| panic!("{entry} has a route"));
        let display = data.gameobject_templates[&entry].display_id;
        let offset = transports::deck(display);
        let lines = transports::schedule(data, route);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].starts_with(&format!("Transport {entry} period {period} now ")));
        assert!(number(&lines[0], "now") < period);
        let stops: Vec<&transports::Keyframe> = route.frames.iter().filter(|f| f.stop).collect();
        assert_eq!(stops.len(), 2, "{entry}");
        for ((line, f), (map, x, y, arrive, depart)) in lines[1..].iter().zip(stops).zip(docks) {
            is_the_stop(line, route, f, offset);
            assert_eq!(f.map, map, "{line}");
            let (fx, fy, _) = f.position;
            assert!((fx - x).abs() < 0.1 && (fy - y).abs() < 0.1, "{line}");
            let ms = |s: f32| (s * 1000.0) as i64;
            assert!((i64::from(f.arrive_ms) - ms(arrive)).abs() <= 100, "{line}");
            assert!((i64::from(f.depart_ms) - ms(depart)).abs() <= 100, "{line}");
            let stay = f.depart_ms - f.arrive_ms;
            assert!(
                (59_999..=60_001).contains(&stay),
                "a minute at the dock: {stay}"
            );
            // The dock's own ground is near the deck's spot, at its height:
            // a step from the pier's end.
            let [dx, dy, dz] = numbers::<3>(line, "deck").map(|v| v as f32);
            let Some(nav) = navs[map as usize].as_mut() else {
                eprintln!("passed over: no navmesh of map {map} to find {entry}'s pier on");
                continue;
            };
            let mut pier: Option<(f32, Vector3d)> = None;
            for i in -18..=18 {
                for j in -18..=18 {
                    let (x, y) = (dx + i as f32, dy + j as f32);
                    if let Some(z) = nav.ground(x, y, dz)
                        && (z - dz).abs() <= 3.0
                    {
                        let far = (dx - x).hypot(dy - y);
                        if pier.is_none_or(|(d, _)| far < d) {
                            pier = Some((far, Vector3d { x, y, z }));
                        }
                    }
                }
            }
            let (far, at) = pier.unwrap_or_else(|| panic!("no pier by {line}"));
            assert!(
                far <= 16.0,
                "{line}: the pier's end {at:?} is {far} yards off"
            );
            eprintln!(
                "{entry} on map {map}: the pier's end {:.1} {:.1} {:.1}, {far:.1} yards from the deck's spot",
                at.x, at.y, at.z
            );
        }
        // The deck: within what a movement packet may carry
        // (`movement.rs`'s `finite`), and a floor of the model with nothing
        // over it for three yards.
        let d = offset.unwrap_or_else(|| panic!("the deck of display {display} is known"));
        assert!(d.x.abs() <= 50.0 && d.y.abs() <= 50.0 && d.z.abs() <= 100.0);
        let Some(model) = models.get(&display) else {
            eprintln!("passed over: no model of display {display} in the bake");
            continue;
        };
        for above in [1.0, 3.0] {
            let floor = model.floor_under(d.x, d.y, d.z + above);
            assert!(
                floor.is_some_and(|f| (f - d.z).abs() < 0.25),
                "display {display}: the floor under {above} over {d:?} is {floor:?}"
            );
        }
    }
}
