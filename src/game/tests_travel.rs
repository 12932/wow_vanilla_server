//! Travelling past the starting areas: the boats' and zeppelins' clock.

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
