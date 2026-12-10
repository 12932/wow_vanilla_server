//! Hyperspawn (`[hyperspawn]`, `map/hyperspawn.rs`): in a starting area,
//! the faster a pocket's creatures die, the faster they come back, and its
//! quest objects by the rate they are looted. Each test runs its kills in
//! one query, moving the map's clock itself (`m.now`), so none waits.
//! A named creature (one spawn of its template) is hastened by the crowd
//! waiting about its home instead.
//! The default areas are checked against the real world's navmesh at the
//! end (extended).

use std::sync::Arc;
use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ServerOpcodeMessage;
use wow_world_messages::vanilla::*;

use crate::game::Realm;
use crate::game::data::*;
use crate::game::guid;
use crate::game::harness::{self, Client};
use crate::game::map::creature::Life;
use crate::game::map::{Map, MapKey, ai, hyperspawn, professions};

pub(super) const START: (f32, f32, f32) = (-8949.95, -132.493, 83.5312);
pub(super) const KOBOLD: u32 = 2100;
const ELITE: u32 = 2101;
const RARE: u32 = 2102;
pub(super) const NAMED: u32 = 2103;
const GIVER: u32 = 2104;
pub(super) const CHEST: u32 = 2110;
pub(super) const QUEST_ITEM: u32 = 2120;
pub(super) const NORTHSHIRE: u32 = 9;
pub(super) const ELWYNN: u32 = 12;
pub(super) const DUROTAR: u32 = 14;
/// Yarrog Baneshadow, the Burning Blade Coven's named one.
const YARROG: u32 = 3183;
/// The kobolds' spawns, 1 to 8; the exempt ones' after.
pub(super) const KOBOLDS: std::ops::RangeInclusive<u32> = 1..=8;
pub(super) const ELITES: [u32; 2] = [20, 21];
const RARES: [u32; 2] = [22, 23];
pub(super) const THE_NAMED: u32 = 24;
const GIVERS: [u32; 2] = [25, 26];
const CHESTS: std::ops::RangeInclusive<u32> = 1..=4;
pub(super) const FIVE_MINUTES: Duration = Duration::from_secs(300);
pub(super) const THREE_MINUTES: Duration = Duration::from_secs(180);
pub(super) const FIFTEEN_SECONDS: Duration = Duration::from_secs(15);
/// The copper the named one carries.
const GOLD: u32 = 50;

/// One pocket east of the start (the 50-yard square from x -8950 and y
/// -150): eight kobolds, two elites, two rares, a named one and two quest
/// givers, all at five minutes; four quest chests at three.
pub(super) fn data() -> GameData {
    let mut d = GameData::empty();
    let template = |entry, name: &str, rank, npc_flags| CreatureTemplate {
        entry,
        name: name.into(),
        display_ids: [903, 0, 0, 0],
        display_probabilities: [1, 0, 0, 0],
        level_min: 2,
        level_max: 2,
        faction: 32,
        unit_class: 1,
        health_multiplier: 1.0,
        damage_multiplier: 1.0,
        base_attack_time: 2000,
        rank,
        npc_flags,
        ..Default::default()
    };
    for (entry, name, rank, flags) in [
        (KOBOLD, "Kobold", 0, 0),
        (ELITE, "Elite", 1, 0),
        (RARE, "Rare", 4, 0),
        (NAMED, "Garrick", 0, 0),
        (GIVER, "Giver", 0, 2),
    ] {
        d.creature_templates
            .insert(entry, template(entry, name, rank, flags));
    }
    let named = d.creature_templates.get_mut(&NAMED).unwrap();
    (named.gold_min, named.gold_max) = (GOLD, GOLD);
    let spawn = |guid: u32, entry| CreatureSpawn {
        guid,
        entries: vec![entry],
        map: 0,
        x: START.0 + 5.0 + guid as f32,
        y: START.1 + 5.0,
        z: START.2,
        respawn_min: 300,
        respawn_max: 300,
        ..Default::default()
    };
    let mut spawns: Vec<CreatureSpawn> = KOBOLDS.map(|g| spawn(g, KOBOLD)).collect();
    spawns.extend(ELITES.map(|g| spawn(g, ELITE)));
    spawns.extend(RARES.map(|g| spawn(g, RARE)));
    spawns.push(spawn(THE_NAMED, NAMED));
    spawns.extend(GIVERS.map(|g| spawn(g, GIVER)));
    d.creature_spawns.insert(0, spawns);
    let mut data = [0u32; 24];
    data[1] = CHEST;
    d.gameobject_templates.insert(
        CHEST,
        GameObjectTemplate {
            entry: CHEST,
            kind: 3,
            display_id: 1,
            name: "Milly's Harvest".into(),
            size: 1.0,
            data,
            ..Default::default()
        },
    );
    d.loot.gameobject.insert(
        CHEST,
        vec![LootEntry {
            item: QUEST_ITEM,
            chance: -100.0,
            min: 1,
            max: 1,
            ..Default::default()
        }],
    );
    d.gameobject_spawns.insert(
        0,
        CHESTS
            .map(|g| GameObjectSpawn {
                guid: g,
                entry: CHEST,
                map: 0,
                x: START.0 + 10.0 + 3.0 * g as f32,
                y: START.1 + 12.0,
                z: START.2,
                rotation: [0.0, 0.0, 0.0, 1.0],
                respawn_min: 180,
                respawn_max: 180,
                state: 1,
                ..Default::default()
            })
            .collect(),
    );
    d.areas.insert(
        NORTHSHIRE,
        AreaInfo {
            id: NORTHSHIRE,
            map: 0,
            zone: ELWYNN,
            name: "Northshire Valley".into(),
            ..Default::default()
        },
    );
    d
}

/// The tests of the kill rate's curve, by one player: the crowd's cap
/// ([`hyperspawn::crowd_cap`]) left out of their way.
fn realm() -> Arc<Realm> {
    let mut cfg = harness::test_config();
    cfg.hyperspawn.crowd_quiet = 0.0;
    cfg.hyperspawn.crowd_gain = 100_000.0;
    realm_with(cfg)
}

fn realm_with(cfg: crate::game::RealmConfig) -> Arc<Realm> {
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    Realm::new(cfg, store, startup, data(), None)
}

/// A realm, a player at the start (the killer), and its map.
async fn world() -> (Arc<Realm>, Client, Guid, crate::game::map::MapHandle) {
    let realm = realm();
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(guid::unit(KOBOLD, 1)).await;
    let map = realm.maps.get(&realm, MapKey::world(0));
    (realm, a, g, map)
}

/// The creature of spawn `s`, as it is now.
pub(super) fn of_spawn(m: &Map, s: u32) -> Guid {
    m.creatures
        .iter()
        .find(|(_, c)| c.spawn_guid == Some(s))
        .map(|(_, c)| c.guid)
        .expect("the spawn's creature")
}

/// Every creature and object of the map in `area` (the tests have no
/// navmesh: what hyperspawn falls back on).
pub(super) fn place_in(m: &mut Map, area: u32) {
    for (_, c) in m.creatures.iter_mut() {
        c.zone_area = Some((ELWYNN, area));
    }
    for (_, o) in m.gameobjects.iter_mut() {
        o.zone_area = Some((ELWYNN, area));
    }
}

/// Spawn `s` killed by `by`: how long until it comes back.
pub(super) fn kill(m: &mut Map, s: u32, by: Guid) -> Duration {
    let g = of_spawn(m, s);
    ai::die(m, g, by);
    match m.creature(g).map(|c| c.life) {
        Some(Life::Dead { respawn_at, .. }) => respawn_at - m.now,
        _ => panic!("dead"),
    }
}

/// Every dead creature back now, in `area`.
pub(super) fn bring_back(m: &mut Map, area: u32) {
    let now = m.now;
    for (_, c) in m.creatures.iter_mut() {
        if let Life::Dead { respawn_at, .. } = &mut c.life {
            *respawn_at = now;
        }
    }
    ai::update_dead(m);
    place_in(m, area);
}

/// The kobolds killed `rounds` times over, each brought back at once:
/// their respawns, in order.
pub(super) fn rounds(m: &mut Map, by: Guid, area: u32, rounds: usize) -> Vec<Duration> {
    let mut out = Vec::new();
    for _ in 0..rounds {
        for s in KOBOLDS {
            out.push(kill(m, s, by));
        }
        bring_back(m, area);
    }
    out
}

#[tokio::test]
async fn a_quiet_pocket_respawns_at_its_normal_time() {
    let (_realm, _a, g, map) = world().await;
    let times = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            // A kill a minute: 0.5 a minute in the window's score, a
            // sixteenth a spawn, under the quiet rate.
            let mut times = Vec::new();
            for s in [1, 2, 3] {
                times.push(kill(m, s, g));
                m.now += Duration::from_secs(60);
            }
            times
        })
        .await
        .unwrap();
    assert_eq!(times, vec![FIVE_MINUTES; 3]);
}

/// The crowd's cap, at its defaults: one player clearing the pocket as
/// fast as it comes back is no crowd, its respawns their normal time
/// however fast it kills (the kill rate fed on its own hastened respawns:
/// a few players at the Defias' camps kept them at the floor); ten players
/// about its eight kobolds (1.25 a spawn) are, the factor capped at 6.
#[tokio::test]
async fn a_few_players_killing_fast_are_no_crowd() {
    let realm = realm_with(harness::test_config());
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(guid::unit(KOBOLD, 1)).await;
    let map = realm.maps.get(&realm, MapKey::world(0));
    let alone = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10)
        })
        .await
        .unwrap();
    assert!(alone.iter().all(|t| *t == FIVE_MINUTES), "{alone:?}");
    let mut others = Vec::new();
    for k in 0..9 {
        let mut c = Client::connect(&realm, &format!("B{k}"));
        c.enter(&format!("Bob{}", (b'a' + k) as char), Race::Human, Class::Warrior).await;
        others.push(c);
    }
    let crowded = map
        .query(move |m| {
            bring_back(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10)
        })
        .await
        .unwrap();
    assert_eq!(*crowded.last().unwrap(), Duration::from_secs(50), "{crowded:?}");
}

#[tokio::test]
async fn a_hot_pocket_respawns_at_its_floor() {
    let (_realm, _a, g, map) = world().await;
    let times = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10)
        })
        .await
        .unwrap();
    assert_eq!(times[0], FIVE_MINUTES, "the first kill is quiet");
    // Faster with each kill; then at the floor.
    assert!(times.windows(2).all(|w| w[1] <= w[0]), "{times:?}");
    assert!(times[20] < Duration::from_secs(30), "{times:?}");
    assert_eq!(*times.last().unwrap(), Duration::from_secs(2));
}

/// A pocket's first kill, at its full time while the pocket was quiet,
/// comes back as the pocket heats: its respawn brought forward to what the
/// hotter factor makes of it from its death, not a whole respawn on.
#[tokio::test]
async fn a_pockets_first_kills_come_back_as_it_heats() {
    let (_realm, _a, g, map) = world().await;
    let (first, left) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            let s = *KOBOLDS.start();
            let first = kill(m, s, g);
            let corpse = of_dead(m, s);
            for s in KOBOLDS.into_iter().skip(1) {
                m.now += Duration::from_secs(1);
                kill(m, s, g);
            }
            let left = match m.creature(corpse).map(|c| c.life) {
                Some(Life::Dead { respawn_at, .. }) => respawn_at.saturating_duration_since(m.now),
                _ => panic!("still dead"),
            };
            (first, left)
        })
        .await
        .unwrap();
    assert_eq!(first, FIVE_MINUTES, "quiet at its death");
    assert!(left < Duration::from_secs(60), "brought forward: {left:?}");
}

/// The dead creature of spawn `s`.
pub(super) fn of_dead(m: &Map, s: u32) -> Guid {
    m.creatures
        .iter()
        .find(|(_, c)| c.spawn_guid == Some(s) && !c.alive())
        .map(|(_, c)| c.guid)
        .expect("the spawn's corpse")
}

#[tokio::test]
async fn a_creature_outside_the_areas_is_unchanged() {
    let (_realm, _a, g, map) = world().await;
    let times = map
        .query(move |m| {
            place_in(m, ELWYNN);
            rounds(m, g, ELWYNN, 10)
        })
        .await
        .unwrap();
    assert!(times.iter().all(|t| *t == FIVE_MINUTES), "{times:?}");
}

#[tokio::test]
async fn elites_rares_named_and_quest_givers_are_exempt() {
    let (_realm, _a, g, map) = world().await;
    let (times, before, after) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10);
            let at = m.creature(of_spawn(m, 1)).unwrap().home;
            let before = hyperspawn::reading(m, at).1;
            let mut times = Vec::new();
            for s in ELITES
                .into_iter()
                .chain(RARES)
                .chain([THE_NAMED])
                .chain(GIVERS)
            {
                times.push(kill(m, s, g));
            }
            (times, before, hyperspawn::reading(m, at).1)
        })
        .await
        .unwrap();
    assert_eq!(before.factor, 150.0, "the pocket is at its most");
    assert_eq!(before.spawns, 8.0, "only the kobolds count");
    assert!(times.iter().all(|t| *t == FIVE_MINUTES), "{times:?}");
    assert_eq!(before, after, "their kills don't count");
}

#[tokio::test]
async fn decay_brings_the_factor_back_down() {
    let (_realm, _a, g, map) = world().await;
    let (factors, quiet) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10);
            let at = m.creature(of_spawn(m, 1)).unwrap().home;
            let mut factors = Vec::new();
            for _ in 0..6 {
                factors.push(hyperspawn::reading(m, at).1.factor);
                m.now += Duration::from_secs(82);
            }
            m.now += Duration::from_secs(1200);
            (factors, kill(m, 1, g))
        })
        .await
        .unwrap();
    assert_eq!(factors[0], 150.0);
    // 80 kills: after three windows of 82 s, 80/e³ ≈ 3.98 in the score,
    // 2.91 a minute, 0.364 a spawn: 1 + (0.364 - 0.3) × 80; after four,
    // 0.134 a spawn, quiet.
    assert!((factors[3] - 6.14).abs() < 0.3, "{factors:?}");
    assert_eq!(factors[4], 1.0, "{factors:?}");
    assert!(factors.windows(2).all(|w| w[1] <= w[0]), "{factors:?}");
    assert_eq!(factors[5], 1.0, "{factors:?}");
    assert_eq!(quiet, FIVE_MINUTES, "quiet again");
}

/// A hastened kobold whose corpse has loot on it waits for its looter;
/// looted clean, it comes back.
#[tokio::test]
async fn a_hastened_corpse_with_loot_holds_its_respawn() {
    let (_realm, _a, g, map) = world().await;
    let (waited, back) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            rounds(m, g, NORTHSHIRE, 10);
            assert_eq!(kill(m, 1, g), Duration::from_secs(2));
            let kobold = of_spawn(m, 1);
            m.creature_mut(kobold).unwrap().fields.set_flag(
                crate::game::fields::UNIT_DYNAMIC_FLAGS,
                crate::game::map::loot::DYNFLAG_LOOTABLE,
                true,
            );
            m.now += Duration::from_secs(3);
            ai::update_dead(m);
            let waited = matches!(m.creature(kobold).map(|c| c.life), Some(Life::Dead { .. }));
            m.creature_mut(kobold).unwrap().fields.set_flag(
                crate::game::fields::UNIT_DYNAMIC_FLAGS,
                crate::game::map::loot::DYNFLAG_LOOTABLE,
                false,
            );
            ai::update_dead(m);
            let g = of_spawn(m, 1);
            (
                waited,
                matches!(m.creature(g).map(|c| c.life), Some(Life::Alive)),
            )
        })
        .await
        .unwrap();
    assert!(waited, "its loot held it");
    assert!(back, "looted, it came back");
}

/// The chests' respawns as each is looted, `rounds` times over, each back
/// at once.
pub(super) fn loot_rounds(m: &mut Map, by: Guid, rounds: usize) -> Vec<Duration> {
    let mut out = Vec::new();
    for _ in 0..rounds {
        place_in(m, NORTHSHIRE);
        for s in CHESTS {
            professions::object_looted(m, by, guid::game_object(CHEST, s));
            let at = m
                .loot_state
                .respawns
                .iter()
                .find(|(_, x)| *x == s)
                .map(|(t, _)| *t)
                .expect("waiting to come back");
            out.push(at - m.now);
        }
        let now = m.now;
        for (t, _) in m.loot_state.respawns.iter_mut() {
            *t = now;
        }
        professions::respawn_nodes(m);
    }
    out
}

#[tokio::test]
async fn a_quest_object_looted_fast_comes_back_fast() {
    let (_realm, _a, g, map) = world().await;
    let (times, hot) = map
        .query(move |m| {
            let times = loot_rounds(m, g, 10);
            (times, hyperspawn::hot_pockets(m))
        })
        .await
        .unwrap();
    assert_eq!(times[0], THREE_MINUTES, "the first is quiet");
    assert!(times.windows(2).all(|w| w[1] <= w[0]), "{times:?}");
    assert_eq!(*times.last().unwrap(), Duration::from_secs(2));
    assert_eq!(hot, 1, "the chests' pocket is hot");
}

#[tokio::test]
async fn quest_objects_are_left_alone_with_objects_off() {
    let mut cfg = harness::test_config();
    cfg.hyperspawn.objects = false;
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    let realm = Realm::new(cfg, store, startup, data(), None);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(guid::game_object(CHEST, 1)).await;
    let map = realm.maps.get(&realm, MapKey::world(0));
    let times = map.query(move |m| loot_rounds(m, g, 5)).await.unwrap();
    assert!(times.iter().all(|t| *t == THREE_MINUTES), "{times:?}");
}

/// `.hyperspawn` shows the pocket a GM stands in.
#[tokio::test]
async fn hyperspawn_shows_the_pocket_where_the_gm_stands() {
    let (_realm, mut a, g, map) = world().await;
    map.query(move |m| {
        place_in(m, NORTHSHIRE);
        m.players.get_mut(&g).unwrap().area = NORTHSHIRE;
        rounds(m, g, NORTHSHIRE, 2);
    })
    .await
    .unwrap();
    a.say(".hyperspawn").await;
    let text = a.system_message("Pocket").await;
    assert!(
        text.contains("Area 9 (Northshire Valley): a hyperspawn area"),
        "{text}"
    );
    assert!(text.contains("creatures 8 spawns"), "{text}");
    assert!(text.contains("quest objects 4 spawns"), "{text}");
}

/// `n` more players at the start, 29 yards from the named creature's home:
/// with Alice, the crowd about it.
pub(super) async fn others(realm: &Arc<Realm>, n: u8) -> Vec<Client> {
    let mut out = Vec::new();
    for k in 0..n {
        let mut c = Client::connect(realm, &format!("B{k}"));
        c.enter(&format!("Bob{}", (b'a' + k) as char), Race::Human, Class::Warrior)
            .await;
        out.push(c);
    }
    out
}

/// `who` moved `dx` yards along x, where they stand (no client told).
fn shift(m: &mut Map, who: &[Guid], dx: f32) {
    for g in who {
        m.players.get_mut(g).unwrap().movement.position.x += dx;
    }
}

/// How long until the dead creature `g` comes back.
pub(super) fn left(m: &Map, g: Guid) -> Duration {
    match m.creature(g).map(|c| c.life) {
        Some(Life::Dead { respawn_at, .. }) => respawn_at.saturating_duration_since(m.now),
        _ => panic!("still dead"),
    }
}

/// The named rule: six living players within 50 yards of a named
/// creature's home when it dies, it comes back 15 s after its death.
#[tokio::test]
async fn a_named_creature_with_six_about_comes_back_in_fifteen_seconds() {
    let (realm, _a, g, map) = world().await;
    let _others = others(&realm, 5).await;
    let time = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            kill(m, THE_NAMED, g)
        })
        .await
        .unwrap();
    assert_eq!(time, FIFTEEN_SECONDS);
}

/// Five about it are no crowd: a sixth beyond the 50 yards and a seventh
/// lying dead don't make them one. It keeps its normal respawn, and keeps
/// it as the map looks at it again.
#[tokio::test]
async fn a_named_creature_with_five_about_keeps_its_normal_respawn() {
    let (realm, _a, g, map) = world().await;
    let others = others(&realm, 6).await;
    let (far, dead) = (others[4].guid, others[5].guid);
    let (time, later) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            // 69 yards from its home.
            shift(m, &[far], -40.0);
            crate::game::map::death::kill(m, dead);
            let time = kill(m, THE_NAMED, g);
            let corpse = of_dead(m, THE_NAMED);
            m.now += Duration::from_secs(20);
            ai::update_dead(m);
            (time, left(m, corpse))
        })
        .await
        .unwrap();
    assert_eq!(time, FIVE_MINUTES);
    assert_eq!(later, Duration::from_secs(280));
}

/// A named creature killed with no crowd about waits on its normal
/// respawn; five more arriving, it is brought forward to 15 s after its
/// death, and comes back then, beside its corpse.
#[tokio::test]
async fn six_arriving_while_a_named_creature_waits_bring_it_forward() {
    let (realm, _a, g, map) = world().await;
    let (died, time) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            (m.now, kill(m, THE_NAMED, g))
        })
        .await
        .unwrap();
    assert_eq!(time, FIVE_MINUTES, "alone at its death");
    let _others = others(&realm, 5).await;
    let (due, back) = map
        .query(move |m| {
            let corpse = of_dead(m, THE_NAMED);
            // The map's next look at its named dead.
            m.now += Duration::from_secs(2);
            ai::update_dead(m);
            let due = m.now + left(m, corpse);
            m.now = due;
            ai::update_dead(m);
            let new = of_spawn(m, THE_NAMED);
            (due, new != corpse && m.creature(new).is_some_and(|c| c.alive()))
        })
        .await
        .unwrap();
    assert_eq!(due, died + FIFTEEN_SECONDS);
    assert!(back, "back at its time");
}

/// One whose 15 s are past when the crowd gathers comes back at once:
/// beside its corpse still, which lies its own time out, its loot on it.
#[tokio::test]
async fn a_crowd_gathering_late_brings_a_named_creature_back_at_once() {
    let (realm, _a, g, map) = world().await;
    let others = others(&realm, 5).await;
    let them: Vec<Guid> = others.iter().map(|c| c.guid).collect();
    let (time, waiting, back, lies) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            shift(m, &them, -40.0);
            let time = kill(m, THE_NAMED, g);
            let corpse = of_dead(m, THE_NAMED);
            m.now += Duration::from_secs(60);
            ai::update_dead(m);
            let waiting = left(m, corpse);
            shift(m, &them, 40.0);
            m.now += Duration::from_secs(1);
            ai::update_dead(m);
            let new = of_spawn(m, THE_NAMED);
            (
                time,
                waiting,
                new != corpse && m.creature(new).is_some_and(|c| c.alive()),
                m.creature(corpse)
                    .is_some_and(|c| !c.alive() && !c.despawned && c.loot.is_some()),
            )
        })
        .await
        .unwrap();
    assert_eq!(time, FIVE_MINUTES, "the others away at its death");
    assert_eq!(waiting, Duration::from_secs(240), "and a minute on");
    assert!(back, "back as they gathered");
    assert!(lies, "its corpse still there");
}

/// Outside hyperspawn's areas a crowd changes nothing, at the death or
/// after it.
#[tokio::test]
async fn a_named_creature_outside_the_areas_keeps_its_normal_respawn() {
    let (realm, _a, g, map) = world().await;
    let _others = others(&realm, 5).await;
    let (time, later) = map
        .query(move |m| {
            place_in(m, ELWYNN);
            let time = kill(m, THE_NAMED, g);
            let corpse = of_dead(m, THE_NAMED);
            m.now += Duration::from_secs(20);
            ai::update_dead(m);
            (time, left(m, corpse))
        })
        .await
        .unwrap();
    assert_eq!(time, FIVE_MINUTES);
    assert_eq!(later, Duration::from_secs(280));
}

/// A named creature listed in `named_also` is taken outside the areas
/// too (the navmesh gives Yarrog Baneshadow's cave Durotar's id); a
/// kobold listed there is still a kobold, and outside them.
#[tokio::test]
async fn a_named_creature_listed_is_taken_outside_the_areas() {
    let mut cfg = harness::test_config();
    cfg.hyperspawn.named_also = vec![NAMED, KOBOLD];
    let realm = realm_with(cfg);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    let _others = others(&realm, 5).await;
    let map = realm.maps.get(&realm, MapKey::world(0));
    let (named, kobolds) = map
        .query(move |m| {
            place_in(m, ELWYNN);
            (kill(m, THE_NAMED, g), rounds(m, g, ELWYNN, 10))
        })
        .await
        .unwrap();
    assert_eq!(named, FIFTEEN_SECONDS);
    assert!(kobolds.iter().all(|t| *t == FIVE_MINUTES), "{kobolds:?}");
}

/// `named_crowd = 0` turns the rule off; and a `named_secs` longer than
/// the creature's own respawn leaves it its own.
#[tokio::test]
async fn a_named_crowd_of_none_turns_the_named_rule_off() {
    for (crowd, secs) in [(0, 15.0), (6, 600.0)] {
        let mut cfg = harness::test_config();
        cfg.hyperspawn.named_crowd = crowd;
        cfg.hyperspawn.named_secs = secs;
        let realm = realm_with(cfg);
        let mut a = Client::connect(&realm, "A");
        let g = a.enter("Alice", Race::Human, Class::Warrior).await;
        let _others = others(&realm, 5).await;
        let map = realm.maps.get(&realm, MapKey::world(0));
        let (time, later) = map
            .query(move |m| {
                place_in(m, NORTHSHIRE);
                let time = kill(m, THE_NAMED, g);
                let corpse = of_dead(m, THE_NAMED);
                m.now += Duration::from_secs(20);
                ai::update_dead(m);
                (time, left(m, corpse))
            })
            .await
            .unwrap();
        assert_eq!(time, FIVE_MINUTES, "named_crowd {crowd}, named_secs {secs}");
        assert_eq!(later, Duration::from_secs(280));
    }
}

/// The corpse of a named creature hastened stays as the next one comes:
/// dead, under its own GUID, its loot on it, the new one another creature
/// beside it. A party of five killed it: one of them who didn't strike the
/// blow opens the corpse after the respawn, and its gold goes to the five.
#[tokio::test]
async fn a_named_corpse_and_its_loot_outlive_its_hastened_respawn() {
    let (realm, a, ga, map) = world().await;
    // Four with Alice in her party; the sixth is a stranger.
    let mut others = others(&realm, 5).await;
    for (k, who) in others.iter_mut().take(4).enumerate() {
        a.send(CMSG_GROUP_INVITE {
            name: format!("Bob{}", (b'a' + k as u8) as char),
        })
        .await;
        who.wait_for("SMSG_GROUP_INVITE", |m| {
            matches!(m, ServerOpcodeMessage::SMSG_GROUP_INVITE(_)).then_some(())
        })
        .await;
        who.send(CMSG_GROUP_ACCEPT {}).await;
        who.wait_for("SMSG_GROUP_LIST", |m| match m {
            ServerOpcodeMessage::SMSG_GROUP_LIST(l) => (!l.members.is_empty()).then_some(()),
            _ => None,
        })
        .await;
    }
    let party: Vec<Guid> = std::iter::once(ga)
        .chain(others.iter().take(4).map(|c| c.guid))
        .collect();
    let stranger = others[4].guid;
    let (time, corpse, at, lies, new) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            let time = kill(m, THE_NAMED, ga);
            let corpse = of_dead(m, THE_NAMED);
            m.now += Duration::from_secs(16);
            ai::update_dead(m);
            let c = m.creature(corpse).expect("the corpse");
            let lies = matches!(c.life, Life::Dead { .. })
                && !c.despawned
                && c.fields.get_u32(crate::game::fields::UNIT_DYNAMIC_FLAGS)
                    & crate::game::map::loot::DYNFLAG_LOOTABLE
                    != 0
                && crate::game::map::loot::loot_ref(m, corpse).is_some_and(|l| l.gold == GOLD);
            let new = of_spawn(m, THE_NAMED);
            (
                time,
                corpse,
                c.position,
                lies,
                new != corpse && m.creature(new).is_some_and(|c| c.alive()),
            )
        })
        .await
        .unwrap();
    assert_eq!(time, FIFTEEN_SECONDS);
    assert!(lies, "the corpse lies there, its loot on it");
    assert!(new, "the next one stands beside it");
    // Bob walks to the corpse and opens it.
    let bob = &mut others[0];
    let gb = bob.guid;
    bob.heartbeat(at.x, at.y, at.z).await;
    for _ in 0..200 {
        let there = map
            .query(move |m| m.players.get(&gb).is_some_and(|p| p.position().x == at.x))
            .await
            .unwrap();
        if there {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    bob.send(CMSG_LOOT { guid: corpse }).await;
    bob.wait_for("SMSG_LOOT_RESPONSE", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_LOOT_RESPONSE(_)).then_some(())
    })
    .await;
    bob.send(CMSG_LOOT_MONEY {}).await;
    bob.wait_for("SMSG_LOOT_CLEAR_MONEY", |m| {
        matches!(m, ServerOpcodeMessage::SMSG_LOOT_CLEAR_MONEY).then_some(())
    })
    .await;
    let (shares, strangers) = map
        .query(move |m| {
            let money = |g: &Guid| m.players.get(g).map_or(0, |p| p.money());
            (party.iter().map(money).collect::<Vec<_>>(), money(&stranger))
        })
        .await
        .unwrap();
    assert_eq!(shares, vec![GOLD / 5; 5], "a fifth each");
    assert_eq!(strangers, 0);
}

/// A kobold beside the named creature is still the kill rate's: with the
/// same six about, its first kill is at its normal time, not 15 s on, and
/// its pocket heats to the floor as before; the named creature's kills
/// count in no pocket, and no pocket's heat is its.
#[tokio::test]
async fn an_ordinary_creature_beside_a_named_one_is_the_kill_rates() {
    let (realm, _a, g, map) = world().await;
    let _others = others(&realm, 5).await;
    let (first, named, before, after, hot, named_hot) = map
        .query(move |m| {
            place_in(m, NORTHSHIRE);
            let first = kill(m, 1, g);
            let at = m.creature(of_spawn(m, 2)).unwrap().home;
            let before = hyperspawn::reading(m, at).1;
            let named = kill(m, THE_NAMED, g);
            let after = hyperspawn::reading(m, at).1;
            bring_back(m, NORTHSHIRE);
            let hot = rounds(m, g, NORTHSHIRE, 10);
            (
                first,
                named,
                before,
                after,
                *hot.last().unwrap(),
                kill(m, THE_NAMED, g),
            )
        })
        .await
        .unwrap();
    assert_eq!(first, FIVE_MINUTES, "a quiet pocket's first kill");
    assert_eq!(named, FIFTEEN_SECONDS);
    assert_eq!(before, after, "the named one's kill counts in no pocket");
    assert_eq!(hot, Duration::from_secs(2), "the kobolds at their floor");
    assert_eq!(named_hot, FIFTEEN_SECONDS, "the named one at its own");
}

/// `.hyperspawn` gives the named rule's reading too: the named creature
/// whose home is nearest, the living players about it, and whether its
/// death now would be hastened.
#[tokio::test]
async fn hyperspawn_shows_the_named_creature_nearest_the_gm() {
    let (realm, mut a, g, map) = world().await;
    map.query(move |m| {
        place_in(m, NORTHSHIRE);
        m.players.get_mut(&g).unwrap().area = NORTHSHIRE;
    })
    .await
    .unwrap();
    a.say(".hyperspawn").await;
    let text = a.system_message("Nearest named").await;
    assert!(
        text.contains(
            "Nearest named: Garrick (2103), its home 29 yards off, 1 living players within \
             50 yards of it (6 hasten it): its normal respawn."
        ),
        "{text}"
    );
    let _others = others(&realm, 5).await;
    a.clear();
    a.say(".hyperspawn").await;
    let text = a.system_message("Nearest named").await;
    assert!(
        text.contains("6 living players within 50 yards of it (6 hasten it): back 15 s after its death."),
        "{text}"
    );
    let reading = map
        .query(move |m| {
            let at = m.players.get(&g).unwrap().position();
            hyperspawn::named_reading(m, at)
        })
        .await
        .unwrap()
        .expect("a named creature");
    assert_eq!((reading.entry, reading.about, reading.hastens), (NAMED, 6, true));
}

/// The default areas, on the real world's navmesh: each is the area
/// `AreaTable` names, in its zone, and the starting creatures and quest
/// objects of each race stand in them.
#[test]
#[ignore = "extended"]
fn the_default_areas_are_the_starting_areas_on_the_navmesh() {
    use crate::game::map::nav::Nav;
    let Some(data) = crate::game::data::load::real_data() else {
        return;
    };
    let names: [(u32, &str, u32); 14] = [
        (9, "Northshire Valley", 12),
        (34, "Echo Ridge Mine", 12),
        (59, "Northshire Vineyards", 12),
        (132, "Coldridge Valley", 1),
        (188, "Shadowglen", 141),
        (256, "Aldrassil", 141),
        (257, "Shadowthread Cave", 141),
        (363, "Valley of Trials", 14),
        (365, "Burning Blade Coven", 14),
        (220, "Red Cloud Mesa", 215),
        (221, "Camp Narache", 215),
        (358, "Brambleblade Ravine", 215),
        (154, "Deathknell", 85),
        (155, "Night Web's Hollow", 85),
    ];
    let defaults = crate::config::HyperspawnConfig::default().areas;
    assert_eq!(
        {
            let mut a = defaults.clone();
            a.sort_unstable();
            a
        },
        {
            let mut a: Vec<u32> = names.iter().map(|n| n.0).collect();
            a.sort_unstable();
            a
        }
    );
    for (id, name, zone) in names {
        let a = data.area(id).unwrap_or_else(|| panic!("area {id}"));
        assert_eq!((a.name.as_str(), a.zone), (name, zone), "area {id}");
    }
    let bake = crate::game::harness::real_data("nav");
    // Each race's first creatures and quest objects, by map: two thirds of
    // each at least in the areas. The navmesh gives the deep ends of Echo
    // Ridge Mine and of the Burning Blade Coven their zones' ids (8 of 25
    // Kobold Laborers in Elwynn Forest's, 5 of 37 Vile Familiars in
    // Durotar's), which hyperspawn can't take without the whole zone.
    let creatures: [(u32, &[&str]); 2] = [
        (
            0,
            &[
                "Kobold Vermin",
                "Kobold Laborer",
                "Rockjaw Trogg",
                "Ragged Young Wolf",
                "Mindless Zombie",
                "Young Night Web Spider",
            ],
        ),
        (
            1,
            &[
                "Young Nightsaber",
                "Young Thistle Boar",
                "Mottled Boar",
                "Vile Familiar",
                "Plainstrider",
                "Bristleback Quilboar",
            ],
        ),
    ];
    let objects: [(u32, &[&str]); 2] = [
        (0, &["Milly's Harvest"]),
        (1, &["Cactus Apple", "Moonpetal Lily", "Hyacinth Mushroom"]),
    ];
    let mut seen: ahash::AHashSet<u32> = ahash::AHashSet::new();
    let mut wrong: Vec<String> = Vec::new();
    for (map, which) in creatures {
        let mut nav =
            Nav::open(&bake, if map == 0 { "Azeroth" } else { "Kalimdor" }).expect("the bake");
        for name in which {
            let entries: Vec<u32> = data
                .creature_templates
                .values()
                .filter(|t| t.name == *name)
                .map(|t| t.entry)
                .collect();
            let (mut inside, mut all, mut outside) = (0, 0, Vec::new());
            for s in data.creature_spawns[&map]
                .iter()
                .filter(|s| s.entries.iter().any(|e| entries.contains(e)))
            {
                let at = Vector3d {
                    x: s.x,
                    y: s.y,
                    z: s.z,
                };
                if let Some((_, a)) = nav.zone_and_area(at) {
                    all += 1;
                    if defaults.contains(&a) {
                        inside += 1;
                        seen.insert(a);
                    } else {
                        outside.push((a, at.x as i32, at.y as i32));
                    }
                }
            }
            if all == 0 || inside * 3 < all * 2 {
                wrong.push(format!(
                    "{name}: {inside} of {all} in the areas; outside: {outside:?}"
                ));
            }
        }
    }
    for (map, which) in objects {
        let mut nav =
            Nav::open(&bake, if map == 0 { "Azeroth" } else { "Kalimdor" }).expect("the bake");
        for name in which {
            let (mut inside, mut all, mut outside) = (0, 0, Vec::new());
            for s in data.gameobject_spawns[&map].iter().filter(|s| {
                data.gameobject_templates
                    .get(&s.entry)
                    .is_some_and(|t| t.name == *name)
            }) {
                let at = Vector3d {
                    x: s.x,
                    y: s.y,
                    z: s.z,
                };
                if let Some((_, a)) = nav.zone_and_area(at) {
                    all += 1;
                    if defaults.contains(&a) {
                        inside += 1;
                        seen.insert(a);
                    } else {
                        outside.push((a, at.x as i32, at.y as i32));
                    }
                }
            }
            if all == 0 || inside * 3 < all * 2 {
                wrong.push(format!(
                    "{name}: {inside} of {all} in the areas; outside: {outside:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // Every race's valley has its creatures in it.
    for a in [9, 34, 59, 132, 188, 363, 220, 358, 154, 155] {
        assert!(seen.contains(&a), "nothing found in area {a}");
    }
}

/// On the real world, with its navmesh: Northshire's Kobold Vermin, killed
/// as fast as they come back, come back at the floor; the area is the
/// navmesh's (nothing set by hand).
#[tokio::test]
#[ignore = "extended"]
async fn northshires_kobolds_killed_fast_come_back_fast() {
    let db = crate::game::harness::real_data("db");
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let mut cfg = harness::test_config();
    // One player's kills: the crowd's cap out of the way.
    cfg.hyperspawn.crowd_quiet = 0.0;
    cfg.hyperspawn.crowd_gain = 100_000.0;
    cfg.nav_dir = Some(crate::game::harness::real_data("nav"));
    cfg.terrain_dir = Some(crate::game::harness::real_data("terrain"));
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    let realm = Realm::new(cfg, store, startup, harness::load_real(&db), None);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    let map = realm.maps.get(&realm, MapKey::world(0));
    let (first, last, factor) = map
        .query(move |m| {
            let vermin: Vec<u32> = m
                .realm
                .data
                .creature_templates
                .values()
                .filter(|t| t.name == "Kobold Vermin")
                .map(|t| t.entry)
                .collect();
            // The pocket with the most of them.
            let mut pockets: ahash::AHashMap<(i32, i32), Vec<u32>> = ahash::AHashMap::new();
            for (_, c) in m.creatures.iter() {
                if vermin.contains(&c.entry)
                    && let Some(s) = c.spawn_guid
                {
                    let key = (
                        (c.home.x / 50.0).floor() as i32,
                        (c.home.y / 50.0).floor() as i32,
                    );
                    pockets.entry(key).or_default().push(s);
                }
            }
            let spawns = pockets
                .into_values()
                .max_by_key(Vec::len)
                .expect("Kobold Vermin");
            // Alice among them: the crowd's cap counts the living players
            // about the pocket, and the start is three pockets off.
            let home = m.creature(of_spawn(m, spawns[0])).unwrap().home;
            m.players.get_mut(&g).unwrap().movement.position = home;
            let mut times = Vec::new();
            for _ in 0..40 {
                for s in &spawns {
                    times.push(kill(m, *s, g));
                }
                let now = m.now;
                // Looted clean as they fall.
                for (_, c) in m.creatures.iter_mut() {
                    if let Life::Dead { respawn_at, .. } = &mut c.life {
                        *respawn_at = now;
                        c.fields.set_flag(
                            crate::game::fields::UNIT_DYNAMIC_FLAGS,
                            crate::game::map::loot::DYNFLAG_LOOTABLE,
                            false,
                        );
                    }
                }
                ai::update_dead(m);
                assert!(
                    spawns.iter().all(|s| matches!(
                        m.creature(of_spawn(m, *s)).map(|c| c.life),
                        Some(Life::Alive)
                    )),
                    "all back"
                );
            }
            let at = m.creature(of_spawn(m, spawns[0])).unwrap().home;
            (
                times[0],
                *times.last().unwrap(),
                hyperspawn::reading(m, at).1.factor,
            )
        })
        .await
        .unwrap();
    assert_eq!(first, THREE_MINUTES, "Kobold Vermin's own time, quiet");
    assert_eq!(last, Duration::from_secs(2));
    assert_eq!(factor, 150.0);
}

/// The starting areas' named quest targets, on the real world: each is a
/// named creature as hyperspawn has it (one spawn of its template on its
/// map), kept out by none of its exemptions (rank, a quest giver's flag, a
/// script's name), and its spawn stands in one of the default areas on
/// the navmesh, so the named rule reaches it. All but Yarrog Baneshadow:
/// he stands in the deep end of the Burning Blade Coven, which the navmesh
/// gives Durotar's own id (14), as it does the Vile Familiars about him;
/// `named_also` has him by default, and him alone.
#[test]
#[ignore = "extended"]
fn the_starting_areas_named_targets_are_the_named_rules() {
    use crate::game::map::nav::Nav;
    let Some(data) = crate::game::data::load::real_data() else {
        return;
    };
    // Each with its map and the area the navmesh gives its spawn's place.
    let targets: [(u32, &str, u32, u32); 7] = [
        (103, "Garrick Padfoot", 0, 59),
        (808, "Grik'nir the Cold", 0, 132),
        (1919, "Samuel Fipps", 0, 154),
        (1667, "Meven Korgal", 0, 154),
        (3281, "Sarkoth", 1, 363),
        (YARROG, "Yarrog Baneshadow", 1, DUROTAR),
        (8554, "Chief Sharptusk Thornmantle", 1, 358),
    ];
    let defaults = crate::config::HyperspawnConfig::default().areas;
    assert_eq!(
        crate::config::HyperspawnConfig::default().named_also,
        vec![YARROG]
    );
    let bake = crate::game::harness::real_data("nav");
    let mut wrong: Vec<String> = Vec::new();
    for (entry, name, map, area) in targets {
        let t = data
            .creature_template(entry)
            .unwrap_or_else(|| panic!("template {entry}"));
        assert_eq!(t.name, name, "template {entry}");
        if t.rank != 0 || t.npc_flags & 2 != 0 || !t.script_name.is_empty() {
            wrong.push(format!(
                "{name}: exempt (rank {}, npc_flags {}, script {:?})",
                t.rank, t.npc_flags, t.script_name
            ));
        }
        let spawns: Vec<&CreatureSpawn> = data.creature_spawns[&map]
            .iter()
            .filter(|s| s.entries.contains(&entry))
            .collect();
        if spawns.len() != 1 {
            wrong.push(format!("{name}: {} spawns on map {map}", spawns.len()));
            continue;
        }
        let s = spawns[0];
        let at = Vector3d {
            x: s.x,
            y: s.y,
            z: s.z,
        };
        let mut nav =
            Nav::open(&bake, if map == 0 { "Azeroth" } else { "Kalimdor" }).expect("the bake");
        match nav.zone_and_area(at) {
            Some((_, a)) if a == area && defaults.contains(&a) == (entry != YARROG) => {}
            other => wrong.push(format!(
                "{name}: spawn {} at ({:.0}, {:.0}, {:.0}) in {other:?}, not {area}",
                s.guid, s.x, s.y, s.z
            )),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// On the real world, with its navmesh (nothing set by hand; named by the
/// map's own census): spawn `spawn` of `entry`, killed with one of `race`
/// alone at its home, then again with six there: how long until it came
/// back each time.
async fn named_on_the_real_world(race: Race, spawn: u32, entry: u32) -> (Duration, Duration) {
    let db = crate::game::harness::real_data("db");
    let mut cfg = harness::test_config();
    cfg.nav_dir = Some(crate::game::harness::real_data("nav"));
    cfg.terrain_dir = Some(crate::game::harness::real_data("terrain"));
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    let realm = Realm::new(cfg, store, startup, harness::load_real(&db), None);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", race, Class::Warrior).await;
    let mut them = Vec::new();
    let mut clients = Vec::new();
    for k in 0..5u8 {
        let mut c = Client::connect(&realm, &format!("B{k}"));
        them.push(
            c.enter(&format!("Bob{}", (b'a' + k) as char), race, Class::Warrior)
                .await,
        );
        clients.push(c);
    }
    let map = realm.maps.get(
        &realm,
        MapKey::world(if race == Race::Human { 0 } else { 1 }),
    );
    map.query(move |m| {
        let it = m.creature(of_spawn(m, spawn)).expect("the named one");
        assert_eq!(it.entry, entry);
        let home = it.home;
        m.players.get_mut(&g).unwrap().movement.position = home;
        let alone = kill(m, spawn, g);
        let now = m.now;
        let corpse = of_dead(m, spawn);
        if let Some(Life::Dead { respawn_at, .. }) = m.creature_mut(corpse).map(|c| &mut c.life) {
            *respawn_at = now;
        }
        ai::update_dead(m);
        for p in &them {
            m.players.get_mut(p).unwrap().movement.position = home;
        }
        (alone, kill(m, spawn, g))
    })
    .await
    .unwrap()
}

/// Garrick Padfoot, in Northshire Vineyards: killed with Alice alone at
/// his camp, he comes back at his own time (60 to 65 s); with six there,
/// 15 s after his death.
#[tokio::test]
#[ignore = "extended"]
async fn garrick_padfoot_with_six_about_comes_back_in_fifteen_seconds() {
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let (alone, crowded) = named_on_the_real_world(Race::Human, 80247, 103).await;
    assert!(
        (Duration::from_secs(60)..=Duration::from_secs(65)).contains(&alone),
        "his own time: {alone:?}"
    );
    assert_eq!(crowded, FIFTEEN_SECONDS);
}

/// Yarrog Baneshadow, where the navmesh says Durotar: the same, by
/// `named_also`.
#[tokio::test]
#[ignore = "extended"]
async fn yarrog_baneshadow_with_six_about_comes_back_in_fifteen_seconds() {
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let (alone, crowded) = named_on_the_real_world(Race::Orc, 12303, YARROG).await;
    assert!(
        (Duration::from_secs(60)..=Duration::from_secs(65)).contains(&alone),
        "his own time: {alone:?}"
    );
    assert_eq!(crowded, FIFTEEN_SECONDS);
}
