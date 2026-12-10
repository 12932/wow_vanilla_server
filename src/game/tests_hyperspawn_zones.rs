//! Hyperspawn past the starting areas (`[hyperspawn] zones` and
//! `named_ranks`, `map/hyperspawn.rs`; decision 77 extended): a spawn taken
//! by its zone as by its area; a creature its pool keeps one of up under
//! the named rule, the players by any of the pool's places its crowd; a
//! named elite where its rank is listed; a pocket counting a pool by what
//! it keeps up. Each test runs its kills in one query, on the map's clock,
//! as `tests_hyperspawn`'s do.
//! At the end (extended), each of the fourteen zones the bots quest in on
//! the way to level 22, on the real world: where the navmesh puts a quest's
//! spawn outside the zone the ground gives it; and a chain run's keys on
//! the real world's own named creatures and pools.

use std::sync::Arc;
use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::*;

use super::tests_hyperspawn::{
    CHEST, DUROTAR, ELITES, ELWYNN, FIFTEEN_SECONDS, FIVE_MINUTES, KOBOLD, KOBOLDS, NORTHSHIRE,
    QUEST_ITEM, START, THE_NAMED, THREE_MINUTES, bring_back, kill, left, loot_rounds, others,
    rounds,
};
use crate::game::Realm;
use crate::game::data::scripts::Pool;
use crate::game::data::*;
use crate::game::guid;
use crate::game::harness::{self, Client};
use crate::game::map::{Map, MapKey, ai, hyperspawn, professions};

/// A named creature of three places, its pool keeping one up.
const PROWLER: u32 = 2130;
/// A named elite and a named rare, a spawn each.
const WARLORD: u32 = 2131;
const STALKER: u32 = 2132;
/// Boars of six places in one pocket, their pool keeping three up.
const BOAR: u32 = 2133;
/// Quest chests of eight places in one pocket, their pool keeping two up.
const CRATE: u32 = 2111;
/// Quest chests of two places, their pool keeping both up: one a
/// festival's.
const LANTERN: u32 = 2112;
const PROWLERS: [u32; 3] = [40, 41, 42];
const THE_WARLORD: u32 = 45;
const THE_STALKER: u32 = 46;
const BOARS: std::ops::RangeInclusive<u32> = 50..=55;
const CRATES: std::ops::RangeInclusive<u32> = 10..=17;
const LANTERNS: [u32; 2] = [20, 21];
const FESTIVAL: u32 = 7;
/// The prowler's places, each 200 yards from the next: from the start,
/// (x, y) yards.
const PLACES: [(f32, f32); 3] = [(20.0, 300.0), (20.0, 500.0), (20.0, 700.0)];
const WARLORDS: (f32, f32) = (20.0, -300.0);
const BOARS_AT: (f32, f32) = (300.0, 5.0);
const CRATES_AT: (f32, f32) = (-300.0, 12.0);
const LANTERNS_AT: (f32, f32) = (-500.0, 12.0);

/// `off` yards from the start.
fn at(off: (f32, f32)) -> Vector3d {
    Vector3d {
        x: START.0 + off.0,
        y: START.1 + off.1,
        z: START.2,
    }
}

/// `tests_hyperspawn`'s pocket by the start, and far from it (no pocket
/// about the start's has any of these): the prowler, the warlord and the
/// stalker, the boars, the crates and the lanterns.
fn data() -> GameData {
    let mut d = super::tests_hyperspawn::data();
    let kobold = d.creature_templates[&KOBOLD].clone();
    for (entry, name, rank) in [
        (PROWLER, "Prowler", 0),
        (WARLORD, "Warlord", 1),
        (STALKER, "Stalker", 4),
        (BOAR, "Boar", 0),
    ] {
        d.creature_templates.insert(
            entry,
            CreatureTemplate {
                entry,
                name: name.into(),
                rank,
                ..kobold.clone()
            },
        );
    }
    let spawn = |guid: u32, entry, off: (f32, f32)| {
        let p = at(off);
        CreatureSpawn {
            guid,
            entries: vec![entry],
            map: 0,
            x: p.x,
            y: p.y,
            z: p.z,
            respawn_min: 300,
            respawn_max: 300,
            ..Default::default()
        }
    };
    let spawns = d.creature_spawns.get_mut(&0).unwrap();
    for (g, place) in PROWLERS.into_iter().zip(PLACES) {
        spawns.push(spawn(g, PROWLER, place));
    }
    spawns.push(spawn(THE_WARLORD, WARLORD, WARLORDS));
    spawns.push(spawn(THE_STALKER, STALKER, (WARLORDS.0 + 10.0, WARLORDS.1)));
    for (k, g) in BOARS.enumerate() {
        spawns.push(spawn(g, BOAR, (BOARS_AT.0 + k as f32, BOARS_AT.1)));
    }
    let chest = d.gameobject_templates[&CHEST].clone();
    for (entry, name) in [(CRATE, "Crate"), (LANTERN, "Lantern")] {
        let mut data = [0u32; 24];
        data[1] = entry;
        d.gameobject_templates.insert(
            entry,
            GameObjectTemplate {
                entry,
                name: name.into(),
                data,
                ..chest.clone()
            },
        );
        d.loot.gameobject.insert(
            entry,
            vec![LootEntry {
                item: QUEST_ITEM,
                chance: -100.0,
                min: 1,
                max: 1,
                ..Default::default()
            }],
        );
    }
    let object = |guid: u32, entry, off: (f32, f32)| {
        let p = at(off);
        GameObjectSpawn {
            guid,
            entry,
            map: 0,
            x: p.x,
            y: p.y,
            z: p.z,
            rotation: [0.0, 0.0, 0.0, 1.0],
            respawn_min: 180,
            respawn_max: 180,
            state: 1,
            ..Default::default()
        }
    };
    let objects = d.gameobject_spawns.get_mut(&0).unwrap();
    for (k, g) in CRATES.enumerate() {
        objects.push(object(g, CRATE, (CRATES_AT.0 + 3.0 * k as f32, CRATES_AT.1)));
    }
    for (k, g) in LANTERNS.into_iter().enumerate() {
        objects.push(object(g, LANTERN, (LANTERNS_AT.0 + 3.0 * k as f32, LANTERNS_AT.1)));
    }
    d.event_objects.insert(LANTERNS[1], vec![FESTIVAL as i32]);
    for (entry, max_limit, creatures, objects) in [
        (900, 1, PROWLERS.to_vec(), Vec::new()),
        (901, 3, BOARS.collect(), Vec::new()),
        (902, 2, Vec::new(), CRATES.collect()),
        (903, 2, Vec::new(), LANTERNS.to_vec()),
    ] {
        for g in &creatures {
            d.scripts.creature_pool.insert(*g, entry);
        }
        for g in &objects {
            d.scripts.object_pool.insert(*g, entry);
        }
        d.scripts.pools.insert(
            entry,
            Pool {
                entry,
                max_limit,
                creatures: creatures.into_iter().map(|g: u32| (g, 0.0)).collect(),
                objects: objects.into_iter().map(|g: u32| (g, 0.0)).collect(),
                ..Default::default()
            },
        );
    }
    d
}

fn realm_with(cfg: crate::game::RealmConfig) -> Arc<Realm> {
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    Realm::new(cfg, store, startup, data(), None)
}

/// One player's kills: the crowd's cap out of their way, as
/// `tests_hyperspawn::realm` has it.
fn alone(mut cfg: crate::game::RealmConfig) -> crate::game::RealmConfig {
    cfg.hyperspawn.crowd_quiet = 0.0;
    cfg.hyperspawn.crowd_gain = 100_000.0;
    cfg
}

/// A realm of `cfg`, Alice in it, `more` others with her at the start, and
/// its map.
async fn world(
    cfg: crate::game::RealmConfig,
    more: u8,
) -> (Arc<Realm>, Client, Vec<Client>, Vec<Guid>, crate::game::map::MapHandle) {
    let realm = realm_with(cfg);
    let mut a = Client::connect(&realm, "A");
    let g = a.enter("Alice", Race::Human, Class::Warrior).await;
    a.sees(guid::unit(KOBOLD, 1)).await;
    let others = others(&realm, more).await;
    let all = std::iter::once(g).chain(others.iter().map(|c| c.guid)).collect();
    let map = realm.maps.get(&realm, MapKey::world(0));
    (realm, a, others, all, map)
}

/// Every creature and object of the map in `area` of `zone` (the tests
/// have no navmesh: what hyperspawn falls back on).
fn place(m: &mut Map, zone: u32, area: u32) {
    for (_, c) in m.creatures.iter_mut() {
        c.zone_area = Some((zone, area));
    }
    for (_, o) in m.gameobjects.iter_mut() {
        o.zone_area = Some((zone, area));
    }
}

/// `who` put at `to`, where they stand (no client told).
fn stand(m: &mut Map, who: &[Guid], to: Vector3d) {
    for g in who {
        m.players.get_mut(g).unwrap().movement.position = to;
    }
}

/// The living creature of `entry`: its spawn and itself. One of a pool
/// that keeps one up is at whichever place its pool picked.
fn up(m: &Map, entry: u32) -> (u32, Guid) {
    let mut living = m.creatures.iter().filter(|(_, c)| c.entry == entry && c.alive());
    let (_, c) = living.next().expect("one up");
    assert!(living.next().is_none(), "one up, no more");
    (c.spawn_guid.expect("a spawn's"), c.guid)
}

/// The living `it` dies to `by`: how long until it comes back.
fn fells(m: &mut Map, it: Guid, by: Guid) -> Duration {
    ai::die(m, it, by);
    left(m, it)
}

/// A zone listed takes its creatures whatever their area: Elwynn's own
/// ground (area 12) is in no list of areas, and with `zones = [12]` its
/// kobolds come back at the floor as Northshire's do. With no area listed
/// at all the zone alone turns hyperspawn on. Another zone's stay as they
/// are.
#[tokio::test]
async fn a_zone_listed_takes_its_creatures_whatever_their_area() {
    for (areas, zones, zone, area, last) in [
        (None, vec![ELWYNN], ELWYNN, ELWYNN, Duration::from_secs(2)),
        (Some(vec![]), vec![ELWYNN], ELWYNN, ELWYNN, Duration::from_secs(2)),
        (Some(vec![]), vec![ELWYNN], ELWYNN, NORTHSHIRE, Duration::from_secs(2)),
        (None, vec![ELWYNN], DUROTAR, DUROTAR, FIVE_MINUTES),
        (None, vec![], ELWYNN, ELWYNN, FIVE_MINUTES),
    ] {
        let mut cfg = alone(harness::test_config());
        if let Some(areas) = areas.clone() {
            cfg.hyperspawn.areas = areas;
        }
        cfg.hyperspawn.zones = zones.clone();
        let (_realm, _a, _others, all, map) = world(cfg, 0).await;
        let g = all[0];
        let times = map
            .query(move |m| {
                place(m, zone, area);
                let mut out = Vec::new();
                for _ in 0..10 {
                    for s in KOBOLDS {
                        out.push(kill(m, s, g));
                    }
                    bring_back(m, area);
                    place(m, zone, area);
                }
                out
            })
            .await
            .unwrap();
        assert_eq!(times[0], FIVE_MINUTES, "the first kill is quiet");
        assert_eq!(
            *times.last().unwrap(),
            last,
            "areas {areas:?}, zones {zones:?}, in area {area} of zone {zone}"
        );
    }
}

/// A zone listed takes its quest objects and its named creatures too: the
/// chests of Northshire with no area listed, looted fast, come back at the
/// floor, and Garrick with six about him fifteen seconds after his death.
#[tokio::test]
async fn a_zone_listed_takes_its_quest_objects_and_its_named_creatures() {
    let mut cfg = alone(harness::test_config());
    cfg.hyperspawn.areas = Vec::new();
    cfg.hyperspawn.zones = vec![ELWYNN];
    let (_realm, _a, _others, all, map) = world(cfg, 5).await;
    let g = all[0];
    let (chests, named) = map
        .query(move |m| {
            // `loot_rounds` puts everything in Northshire, of Elwynn.
            let chests = loot_rounds(m, g, 10);
            (chests, kill(m, THE_NAMED, g))
        })
        .await
        .unwrap();
    assert_eq!(chests[0], THREE_MINUTES, "the first is quiet");
    assert_eq!(*chests.last().unwrap(), Duration::from_secs(2));
    assert_eq!(named, FIFTEEN_SECONDS);
}

/// A creature its pool keeps one of up is a named creature: one stands at
/// a time, at one of its pool's three places, and the named rule is its.
/// With six about its places it comes back fifteen seconds after each
/// death, wherever its pool then puts it (beside its corpse too, where the
/// pool picks the place it fell at); its kills count in no pocket.
#[tokio::test]
async fn one_a_pool_keeps_one_of_up_is_a_named_creature() {
    let (_realm, _a, _others, all, map) = world(harness::test_config(), 5).await;
    let g = all[0];
    let (times, back, places, pocket) = map
        .query(move |m| {
            place(m, ELWYNN, NORTHSHIRE);
            stand(m, &all, at(PLACES[0]));
            let (mut times, mut places, mut back) = (Vec::new(), ahash::AHashSet::new(), true);
            for _ in 0..24 {
                let (spawn, it) = up(m, PROWLER);
                places.insert(spawn);
                times.push(fells(m, it, g));
                m.now += FIFTEEN_SECONDS;
                ai::update_dead(m);
                place(m, ELWYNN, NORTHSHIRE);
                back &= m
                    .creatures
                    .iter()
                    .filter(|(_, c)| c.entry == PROWLER && c.alive())
                    .count()
                    == 1;
            }
            (times, back, places.len(), hyperspawn::reading(m, at(PLACES[0])).1)
        })
        .await
        .unwrap();
    assert!(times.iter().all(|t| *t == FIFTEEN_SECONDS), "{times:?}");
    assert!(back, "one up again after each death");
    assert!(places > 1, "its pool picks where");
    assert_eq!((pocket.spawns, pocket.per_minute), (0.0, 0.0), "no pocket's");
}

/// The players by any of a pool's places are its creature's crowd: where
/// it comes back is the pool's pick, so those waiting at another of its
/// places wait on it as those where it fell do. Five at one place and a
/// sixth at another, none where it fell: fifteen seconds. The sixth far
/// from all three: its own time, until they come to one of them.
#[tokio::test]
async fn the_players_by_any_of_a_pools_places_are_its_crowd() {
    let (_realm, _a, _others, all, map) = world(harness::test_config(), 5).await;
    let g = all[0];
    let (together, apart, waiting, gathered) = map
        .query(move |m| {
            place(m, ELWYNN, NORTHSHIRE);
            // The two places it isn't at.
            let elsewhere = |m: &Map| {
                let (spawn, _) = up(m, PROWLER);
                let k = PROWLERS.iter().position(|s| *s == spawn).unwrap();
                (at(PLACES[(k + 1) % 3]), at(PLACES[(k + 2) % 3]))
            };
            let (one, other) = elsewhere(m);
            stand(m, &all[..5], one);
            stand(m, &all[5..], other);
            let (_, it) = up(m, PROWLER);
            let together = fells(m, it, g);
            m.now += FIFTEEN_SECONDS;
            ai::update_dead(m);
            place(m, ELWYNN, NORTHSHIRE);
            let (one, other) = elsewhere(m);
            stand(m, &all[..5], one);
            stand(m, &all[5..], at((0.0, 0.0)));
            let (_, it) = up(m, PROWLER);
            let apart = fells(m, it, g);
            m.now += Duration::from_secs(20);
            ai::update_dead(m);
            let waiting = left(m, it);
            stand(m, &all[5..], other);
            m.now += Duration::from_secs(1);
            ai::update_dead(m);
            let gathered = m
                .creatures
                .iter()
                .filter(|(_, c)| c.entry == PROWLER && c.alive())
                .count();
            (together, apart, waiting, gathered)
        })
        .await
        .unwrap();
    assert_eq!(together, FIFTEEN_SECONDS, "six by its places, none where it fell");
    assert_eq!(apart, FIVE_MINUTES, "five by its places");
    assert_eq!(waiting, Duration::from_secs(280), "and twenty seconds on");
    assert_eq!(gathered, 1, "back as the sixth came to one of its places");
}

/// A named elite is the named rule's where its rank is listed
/// (`named_ranks = [1]`), and only there: by default it keeps its own time
/// with six about it. A named rare, its rank not listed, keeps its own; so
/// do the two elites of one template in a pocket at its most, which are no
/// named creature and no kill rate's.
#[tokio::test]
async fn a_named_elite_is_the_named_rules_where_its_rank_is_listed() {
    for (ranks, elite) in [(vec![], FIVE_MINUTES), (vec![1], FIFTEEN_SECONDS)] {
        let mut cfg = alone(harness::test_config());
        cfg.hyperspawn.named_ranks = ranks.clone();
        let (_realm, _a, _others, all, map) = world(cfg, 5).await;
        let g = all[0];
        let (warlord, stalker, pair, nearest) = map
            .query(move |m| {
                place(m, ELWYNN, NORTHSHIRE);
                rounds(m, g, NORTHSHIRE, 10);
                stand(m, &all, at(WARLORDS));
                let nearest = hyperspawn::named_reading(m, at(WARLORDS)).map(|n| n.entry);
                (
                    kill(m, THE_WARLORD, g),
                    kill(m, THE_STALKER, g),
                    ELITES.map(|s| kill(m, s, g)),
                    nearest,
                )
            })
            .await
            .unwrap();
        assert_eq!(warlord, elite, "named_ranks {ranks:?}");
        assert_eq!(stalker, FIVE_MINUTES, "a rare, not listed");
        assert_eq!(pair, [FIVE_MINUTES; 2], "two of a template: not named");
        // `.hyperspawn` reads the named creatures the rule takes now.
        assert_eq!(nearest == Some(WARLORD), ranks == [1], "{nearest:?}");
    }
}

/// A pocket counts a pool by what it keeps up: the six boars' pocket has
/// three spawns (their pool keeps three up), the eight crates' two; the
/// lanterns' one, the other its festival's, and two once the festival is
/// on. `.hyperspawn` shows the same.
#[tokio::test]
async fn a_pocket_counts_a_pool_by_what_it_keeps_up() {
    let (_realm, mut a, _others, all, map) = world(harness::test_config(), 0).await;
    let g = all[0];
    let (boars, crates, lanterns, festival) = map
        .query(move |m| {
            place(m, ELWYNN, NORTHSHIRE);
            let read = |m: &mut Map| {
                (
                    hyperspawn::reading(m, at(BOARS_AT)).1.spawns,
                    hyperspawn::reading(m, at(CRATES_AT)).2.spawns,
                    hyperspawn::reading(m, at(LANTERNS_AT)).2.spawns,
                )
            };
            let (boars, crates, lanterns) = read(m);
            let on: ahash::AHashSet<u32> = [FESTIVAL].into_iter().collect();
            crate::game::events::apply(m, &on);
            let festival = read(m).2;
            let p = m.players.get_mut(&g).unwrap();
            p.movement.position = at(BOARS_AT);
            p.area = NORTHSHIRE;
            (boars, crates, lanterns, festival)
        })
        .await
        .unwrap();
    assert_eq!(
        (boars, crates, lanterns, festival),
        (3.0, 2.0, 1.0, 2.0),
        "what each pool keeps up"
    );
    a.say(".hyperspawn").await;
    let text = a.system_message("Pocket").await;
    assert!(text.contains("creatures 3 spawns"), "{text}");
    map.query(move |m| m.players.get_mut(&g).unwrap().movement.position = at(CRATES_AT))
        .await
        .unwrap();
    a.clear();
    a.say(".hyperspawn").await;
    let text = a.system_message("Pocket").await;
    assert!(text.contains("quest objects 2 spawns"), "{text}");
}

/// The crates `by` empties as fast as they come back, `rounds` times over:
/// each one's respawn, in order. Its pool puts the next two out where it
/// picks.
fn crate_rounds(m: &mut Map, by: Guid, rounds: usize) -> Vec<Duration> {
    let mut out = Vec::new();
    for _ in 0..rounds {
        place(m, ELWYNN, NORTHSHIRE);
        let crates: Vec<(Guid, u32)> = m
            .gameobjects
            .iter()
            .filter(|(_, o)| o.entry == CRATE)
            .filter_map(|(_, o)| Some((o.guid, o.spawn_guid?)))
            .collect();
        assert_eq!(crates.len(), 2, "two up");
        for (o, s) in crates {
            professions::object_looted(m, by, o);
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

/// Two of a pool due back in the one update leave it at its limit: the
/// crates looted together and back together, round after round, are two
/// up. (The second, off the list of those on their way back with the
/// first, was put out for the first's pick and another for its own: three
/// up of a pool that keeps two.)
#[tokio::test]
async fn two_of_a_pool_due_at_once_leave_it_at_its_limit() {
    let (_realm, _a, _others, all, map) = world(harness::test_config(), 0).await;
    let g = all[0];
    let up = map
        .query(move |m| {
            crate_rounds(m, g, 8);
            m.gameobjects.iter().filter(|(_, o)| o.entry == CRATE).count()
        })
        .await
        .unwrap();
    assert_eq!(up, 2);
}

/// A pool's chests hasten at the crowd they are to: the crates are two
/// chests to those who wait on them, whichever two of their eight places
/// they stand at. Three players about them are a crowd of one and a half a
/// chest, the factor capped at 11 (at the defaults; the first loot's, one
/// use in a pocket of two, is under it); counted by their places they were
/// three to eight, and no crowd at all. One player alone is half a chest's:
/// no crowd either way.
#[tokio::test]
async fn a_pools_chests_hasten_at_the_crowd_they_are_to() {
    for (more, hastened) in [(2, true), (0, false)] {
        let (_realm, _a, _others, all, map) = world(harness::test_config(), more).await;
        let g = all[0];
        let times = map
            .query(move |m| {
                stand(m, &all, at(CRATES_AT));
                crate_rounds(m, g, 5)
            })
            .await
            .unwrap();
        let capped = THREE_MINUTES.div_f32(11.0);
        if hastened {
            assert!(capped < times[0] && times[0] < THREE_MINUTES, "{times:?}");
            assert!(times[1..].iter().all(|t| *t == capped), "{times:?}");
        } else {
            assert!(times.iter().all(|t| *t == THREE_MINUTES), "{times:?}");
        }
    }
}

/// `.hyperspawn` by one of a pool's places names its creature, the places
/// it has, and the players by any of them. (The GM stands where it is up:
/// with no navmesh, a place it isn't at has no area the tests could give.)
#[tokio::test]
async fn hyperspawn_shows_a_pools_named_creature_and_its_places() {
    let (_realm, mut a, _others, all, map) = world(harness::test_config(), 5).await;
    let g = all[0];
    map.query(move |m| {
        place(m, ELWYNN, NORTHSHIRE);
        let (spawn, _) = up(m, PROWLER);
        let k = PROWLERS.iter().position(|s| *s == spawn).unwrap();
        stand(m, &all[..3], at(PLACES[k]));
        stand(m, &all[3..], at(PLACES[(k + 1) % 3]));
        m.players.get_mut(&g).unwrap().area = NORTHSHIRE;
    })
    .await
    .unwrap();
    a.say(".hyperspawn").await;
    let text = a.system_message("Nearest named").await;
    assert!(
        text.contains(
            "Nearest named: Prowler (2130), the nearest of its pool's 3 places 0 yards off, 6 \
             living players within 50 yards of them (6 hasten it): back 15 s after its death."
        ),
        "{text}"
    );
}

/// A zone on the way to level 22, and what its quests have the bots kill,
/// loot and use there: the creatures and objects of the objectives the
/// written guides complete in it (an item more than eight kinds of
/// creature drop left out: Linen Cloth is no zone's).
struct Zone {
    id: u32,
    name: &'static str,
    map: u32,
    creatures: &'static [u32],
    objects: &'static [u32],
    /// Its quest spawns the navmesh puts in another zone, though they
    /// stand on its ground: a creature's (`'c'`) or an object's (`'o'`)
    /// template, the zone and area the navmesh gives, and how many spawns.
    /// `zones` listing this zone alone doesn't take them.
    elsewhere: &'static [(char, u32, u32, u32, usize)],
    /// The spawns of its quests' templates off its ground and in none of
    /// the fourteen zones, as hyperspawn asks (the navmesh's zone, the
    /// terrain's where it has none; 0 where neither has one): template,
    /// zone and how many. The fourteen listed don't take them.
    beyond: &'static [(char, u32, u32, usize)],
}

const ZONES: [Zone; 14] = [
    Zone {
        id: 12,
        name: "Elwynn Forest",
        map: 0,
        creatures: &[
            40, 97, 113, 116, 118, 119, 285, 327, 330, 390, 448, 473, 475, 478, 524, 735, 822, 881, 12423,
        ],
        objects: &[
            176793,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 40,
        name: "Westfall",
        map: 0,
        creatures: &[
            36, 95, 114, 115, 117, 154, 157, 199, 454, 462, 480, 500, 504, 547, 573, 1109, 7051,
        ],
        objects: &[
            290, 1166, 2724, 123214,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 44,
        name: "Redridge Mountains",
        map: 0,
        creatures: &[
            345, 422, 423, 424, 426, 428, 430, 440, 441, 442, 485, 505, 544, 545, 547, 548, 578, 616, 1083,
            14270,
        ],
        objects: &[
            32, 121264, 154357,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 38,
        name: "Loch Modan",
        map: 0,
        creatures: &[
            1161, 1162, 1172, 1173, 1174, 1175, 1176, 1177, 1184, 1185, 1186, 1188, 1189, 1190, 1191, 1192,
            1194, 1195, 1225, 14266,
        ],
        objects: &[
            271,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 1,
        name: "Dun Morogh",
        map: 0,
        creatures: &[
            708, 1115, 1117, 1123, 1125, 1126, 1127, 1128, 1134, 1135, 1196, 1201, 1211, 1388, 1397, 1689,
            1961, 6123, 12427,
        ],
        objects: &[
            272, 176785,
        ],
        // The two at Gnomeregan's gate.
        elsewhere: &[('c', 1211, 721, 721, 2)],
        beyond: &[],
    },
    Zone {
        id: 141,
        name: "Teldrassil",
        map: 1,
        creatures: &[
            1995, 1998, 2015, 2017, 2018, 2019, 2020, 2021, 2022, 2027, 2029, 2030, 2038, 2042, 2152, 6128,
            7235, 7319, 12429,
        ],
        objects: &[
            1673, 4608, 126158,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 148,
        name: "Darkshore",
        map: 1,
        creatures: &[
            2069, 2070, 2071, 2164, 2165, 2167, 2176, 2177, 2178, 2185, 2189, 2190, 2207, 2208, 2212, 2231,
            2233, 2234, 2235, 2236, 2237, 2323, 2324, 2336, 2338, 2339, 3667, 6669, 6788, 12298,
        ],
        objects: &[
            11713, 11714, 12654, 13360, 13872, 16393, 17188, 17189, 175165, 175166, 175207, 176189, 176634,
            177750,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 331,
        name: "Ashenvale",
        map: 1,
        creatures: &[
            616, 3664, 3711, 3712, 3713, 3715, 3717, 3725, 3727, 3728, 3730, 3737, 3739, 3740, 3742, 3819,
            3820, 3821, 3943, 3944, 10559,
        ],
        objects: &[
            17282, 17783, 19015, 19016,
        ],
        elsewhere: &[],
        // One murloc the spawns have on Winterspring's ground.
        beyond: &[('c', 3737, 618, 1)],
    },
    Zone {
        id: 406,
        name: "Stonetalon Mountains",
        map: 1,
        creatures: &[
            3988, 3989, 4005, 4007, 4073, 4074, 11858, 11910, 11911, 11912, 11921,
        ],
        objects: &[
            19541, 19542,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 14,
        name: "Durotar",
        map: 1,
        creatures: &[
            3103, 3104, 3106, 3107, 3110, 3111, 3112, 3113, 3114, 3117, 3118, 3121, 3127, 3128, 3129, 3131,
            3192, 3195, 3196, 3197, 3198, 3199, 3203, 3204, 3205, 3206, 3207, 12430,
        ],
        objects: &[
            3189, 3190, 3192, 3236, 3237, 3240, 3290,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 17,
        name: "The Barrens",
        map: 1,
        creatures: &[
            2172, 2321, 2322, 2323, 3051, 3239, 3240, 3242, 3244, 3245, 3246, 3247, 3249, 3254, 3255, 3256,
            3258, 3260, 3261, 3263, 3265, 3266, 3267, 3268, 3269, 3272, 3273, 3274, 3275, 3276, 3277, 3278,
            3283, 3286, 3381, 3382, 3394, 3396, 3397, 3424, 3425, 3438, 3445, 3452, 3461, 3467, 3471, 3473,
            3474, 6494, 7288, 7307, 7308, 7310, 10668,
        ],
        objects: &[
            3238, 3525, 3640, 3737, 3763, 3764, 3767, 3768, 4072, 6906, 6907, 6908, 58369, 61935, 61936,
            129127, 147557, 175708,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 215,
        name: "Mulgore",
        map: 1,
        creatures: &[
            2949, 2950, 2956, 2957, 2958, 2959, 2960, 2962, 2963, 2964, 2965, 2969, 2970, 2971, 2978, 2979,
            2989, 2990, 3035, 3058, 3232, 3566,
        ],
        objects: &[
            2910, 2912,
        ],
        elsewhere: &[],
        // Five Palemane Skinners in Palemane Rock, where neither the
        // navmesh nor the terrain has an area, and the plains' beasts at
        // the foot of Thunder Bluff, which both give the city.
        beyond: &[
            ('c', 2950, 0, 5),
            ('c', 2957, 1638, 2),
            ('c', 2959, 1638, 3),
            ('c', 2960, 1638, 1),
            ('c', 2965, 1638, 1),
            ('c', 3035, 1638, 1),
            ('c', 3566, 1638, 3),
        ],
    },
    Zone {
        id: 85,
        name: "Tirisfal Glades",
        map: 0,
        creatures: &[
            1520, 1522, 1523, 1525, 1526, 1529, 1532, 1535, 1536, 1537, 1538, 1543, 1544, 1545, 1547, 1548,
            1553, 1554, 1555, 1654, 1655, 1656, 1657, 1660, 1662, 1664, 1665, 1674, 1675, 1753, 1941, 12428,
        ],
        objects: &[
            375, 1165, 37098, 102985, 103600, 175566, 176753,
        ],
        elsewhere: &[],
        beyond: &[],
    },
    Zone {
        id: 130,
        name: "Silverpine Forest",
        map: 0,
        creatures: &[
            1765, 1766, 1769, 1778, 1779, 1780, 1782, 1797, 1923, 1971, 6497, 12431, 12432, 12433,
        ],
        objects: &[
            1571,
        ],
        elsewhere: &[],
        beyond: &[],
    },
];

/// What the navmesh makes of a zone's quest spawns.
#[derive(Debug, Default)]
struct OnTheNavmesh {
    /// The quest spawns standing on the zone's ground: those whose place
    /// the terrain gives an area of the zone (and the few under another's
    /// that the navmesh gives the zone).
    on_its_ground: usize,
    /// Those of them the navmesh has no area for: hyperspawn falls back on
    /// the terrain's, the zone's.
    silent: usize,
    /// Those the navmesh puts in another zone, as [`Zone::elsewhere`] has
    /// them, and each in words.
    elsewhere: Vec<(char, u32, u32, u32, usize)>,
    said: Vec<String>,
    /// The spawns of its quests' templates off its ground: those standing
    /// in another of the fourteen, and those in a zone that is none of
    /// them (template, zone, how many), each in words.
    in_the_others: usize,
    beyond: Vec<(char, u32, u32, usize)>,
    beyond_said: Vec<String>,
}

/// Zone `z`'s quest spawns on the real world: each spawn of its quests'
/// creatures and objects that stands on the zone's ground (the terrain's
/// area there, which the map falls back on), asked of the navmesh as
/// hyperspawn asks (`world::zone_and_area`: the navmesh's zone, else its
/// area's own).
fn on_the_navmesh(z: &Zone) -> Option<OnTheNavmesh> {
    use crate::game::map::nav::Nav;
    use crate::game::map::terrain::Terrain;
    let data = crate::game::data::load::real_data()?;
    let name = if z.map == 0 { "Azeroth" } else { "Kalimdor" };
    let mut nav = Nav::open(&harness::real_data("nav"), name).expect("the bake");
    let mut terrain = Terrain::open(&harness::real_data("terrain"), z.map).expect("the terrain");
    let by_bit: ahash::AHashMap<u32, u32> = data
        .areas
        .values()
        .filter(|a| a.map == z.map)
        .map(|a| (a.explore_bit, a.id))
        .collect();
    let creatures = data.creature_spawns[&z.map]
        .iter()
        .filter_map(|s| {
            let e = s.entries.iter().find(|e| z.creatures.contains(e))?;
            Some(('c', *e, s.x, s.y, s.z))
        });
    let objects = data.gameobject_spawns[&z.map]
        .iter()
        .filter(|s| z.objects.contains(&s.entry))
        .map(|s| ('o', s.entry, s.x, s.y, s.z));
    let mut out = OnTheNavmesh::default();
    let mut elsewhere: std::collections::BTreeMap<(char, u32, u32, u32), usize> = Default::default();
    let mut beyond: std::collections::BTreeMap<(char, u32, u32), usize> = Default::default();
    for (kind, entry, x, y, z_) in creatures.chain(objects) {
        let ground = terrain
            .area_bit(x, y)
            .and_then(|bit| by_bit.get(&u32::from(bit)))
            .map(|a| data.zone_of(*a));
        let navmesh = nav
            .zone_and_area(Vector3d { x, y, z: z_ })
            .map(|(zone, area)| (if zone != 0 { zone } else { data.zone_of(area) }, area));
        if ground != Some(z.id) {
            // Off its ground: another zone's spawn of the same template.
            match navmesh.map(|(zone, _)| zone).or(ground) {
                Some(zone) if zone == z.id => out.on_its_ground += 1,
                Some(zone) if ZONES.iter().any(|o| o.id == zone) => out.in_the_others += 1,
                other => *beyond.entry((kind, entry, other.unwrap_or(0))).or_default() += 1,
            }
            continue;
        }
        out.on_its_ground += 1;
        match navmesh {
            None => out.silent += 1,
            Some((zone, area)) => {
                if zone != z.id {
                    *elsewhere.entry((kind, entry, zone, area)).or_default() += 1;
                }
            }
        }
    }
    let area = |id: u32| data.area(id).map_or("?", |a| a.name.as_str());
    let named = |kind: char, entry: u32| {
        if kind == 'c' {
            data.creature_template(entry).map_or("?", |t| t.name.as_str())
        } else {
            data.gameobject_templates.get(&entry).map_or("?", |t| t.name.as_str())
        }
    };
    for ((kind, entry, zone), n) in beyond {
        out.beyond_said.push(format!(
            "{n} of {} ({kind} {entry}) in {} ({zone})",
            named(kind, entry),
            area(zone)
        ));
        out.beyond.push((kind, entry, zone, n));
    }
    for ((kind, entry, zone, a), n) in elsewhere {
        let what = named(kind, entry);
        out.said.push(format!(
            "{n} of {what} ({kind} {entry}) in {} ({a}) of {} ({zone})",
            area(a),
            area(zone)
        ));
        out.elsewhere.push((kind, entry, zone, a, n));
    }
    Some(out)
}

/// One of the fourteen zones against the navmesh: its quests' spawns are
/// found, and those the navmesh puts outside the zone are the ones its row
/// names, no more and no fewer; so are those of the same templates that
/// stand in none of the fourteen.
fn the_zone_is_its_quest_spawns_on_the_navmesh(id: u32) {
    let z = ZONES.iter().find(|z| z.id == id).expect("one of the fourteen");
    let Some(found) = on_the_navmesh(z) else {
        return;
    };
    assert_eq!(
        data_name(z.id).as_deref(),
        Some(z.name),
        "zone {} in AreaTable",
        z.id
    );
    assert!(
        found.on_its_ground >= 100,
        "{}: {} quest spawns on its ground",
        z.name,
        found.on_its_ground
    );
    assert_eq!(
        found.elsewhere, z.elsewhere,
        "{}: of {} quest spawns on its ground ({} the navmesh has no area for), the navmesh puts \
         outside it: {:#?}",
        z.name, found.on_its_ground, found.silent, found.said
    );
    assert_eq!(
        found.beyond, z.beyond,
        "{}: of its quests' templates, off its ground and in none of the fourteen: {:#?}",
        z.name, found.beyond_said
    );
    // For a run with `--success-output final`: the zone in a line.
    println!(
        "{}: {} quest spawns on its ground, {} the navmesh has no area for, {} it puts outside the zone; \
         {} of the same templates in the other thirteen, {} in none of the fourteen",
        z.name,
        found.on_its_ground,
        found.silent,
        found.elsewhere.iter().map(|e| e.4).sum::<usize>(),
        found.in_the_others,
        found.beyond.iter().map(|e| e.3).sum::<usize>()
    );
}

/// A zone's name in `AreaTable`, itself a zone there.
fn data_name(zone: u32) -> Option<String> {
    let a = crate::game::data::load::real_data()?.area(zone)?;
    (a.zone == 0).then(|| a.name.clone())
}

macro_rules! a_zone_on_the_navmesh {
    ($($test:ident: $zone:expr;)*) => {$(
        #[test]
        #[ignore = "extended"]
        fn $test() {
            the_zone_is_its_quest_spawns_on_the_navmesh($zone);
        }
    )*};
}

a_zone_on_the_navmesh! {
    elwynn_forests_quest_spawns_are_in_it_on_the_navmesh: 12;
    westfalls_quest_spawns_are_in_it_on_the_navmesh: 40;
    redridges_quest_spawns_are_in_it_on_the_navmesh: 44;
    loch_modans_quest_spawns_are_in_it_on_the_navmesh: 38;
    dun_moroghs_quest_spawns_are_in_it_on_the_navmesh: 1;
    teldrassils_quest_spawns_are_in_it_on_the_navmesh: 141;
    darkshores_quest_spawns_are_in_it_on_the_navmesh: 148;
    ashenvales_quest_spawns_are_in_it_on_the_navmesh: 331;
    stonetalons_quest_spawns_are_in_it_on_the_navmesh: 406;
    durotars_quest_spawns_are_in_it_on_the_navmesh: 14;
    the_barrens_quest_spawns_are_in_it_on_the_navmesh: 17;
    mulgores_quest_spawns_are_in_it_on_the_navmesh: 215;
    tirisfals_quest_spawns_are_in_it_on_the_navmesh: 85;
    silverpines_quest_spawns_are_in_it_on_the_navmesh: 130;
}

/// Lakota'mani, the Barrens' kodo of four places, one up at a time.
const LAKOTAMANI: u32 = 3474;
/// Vagash, Dun Morogh's elite yeti of the one spawn.
const VAGASH: u32 = 1388;
/// Hogger, Elwynn's elite gnoll of five places, one up at a time.
const HOGGER: u32 = 448;
/// Tirisfal's Doom Weed, fifty places, nine up at a time.
const DOOM_WEED: u32 = 176_753;

/// What a run of forty through the quest chains sets, as decision 77
/// recommends it ("Past the starting areas"): the fourteen zones, a crowd
/// from a tenth of a player a spawn, three a named creature's crowd, the
/// named elites with them, a respawn divided by twenty at the most. On the
/// real world, its navmesh and terrain (nothing set by hand).
fn chain_run() -> crate::game::RealmConfig {
    let mut cfg = harness::test_config();
    cfg.nav_dir = Some(harness::real_data("nav"));
    cfg.terrain_dir = Some(harness::real_data("terrain"));
    cfg.hyperspawn.zones = ZONES.iter().map(|z| z.id).collect();
    cfg.hyperspawn.crowd_quiet = 0.1;
    cfg.hyperspawn.max_factor = 20.0;
    cfg.hyperspawn.named_crowd = 3;
    cfg.hyperspawn.named_ranks = vec![1];
    cfg
}

/// The real world of `cfg`, `n` of `race` in it, and their continent.
async fn real_world(
    cfg: crate::game::RealmConfig,
    race: Race,
    n: u8,
) -> (Arc<Realm>, Vec<Client>, Vec<Guid>, crate::game::map::MapHandle) {
    let (store, startup) = crate::game::store::Store::open(":memory:").unwrap();
    let data = harness::load_real(&harness::real_data("db"));
    let realm = Realm::new(cfg, store, startup, data, None);
    let (mut clients, mut all) = (Vec::new(), Vec::new());
    for k in 0..n {
        let mut c = Client::connect(&realm, &format!("A{k}"));
        let name = format!("Ann{}", (b'a' + k) as char);
        all.push(c.enter(&name, race, Class::Warrior).await);
        clients.push(c);
    }
    let east = matches!(race, Race::Human | Race::Dwarf | Race::Gnome | Race::Undead);
    let map = realm
        .maps
        .get(&realm, MapKey::world(if east { 0 } else { 1 }));
    (realm, clients, all, map)
}

/// The named creature `entry` of the real world, killed twice where it
/// stands: with the first of `all` by it, the others where they came in;
/// then, back at its own time, with all of them by the place of its that
/// is farthest from it (its own, where it has the one). How long until it
/// came back each time, how many places it has, and how many of it stood
/// fifteen seconds after the second death.
fn named_twice(m: &mut Map, entry: u32, all: &[Guid]) -> (Duration, Duration, usize, usize) {
    use crate::game::map::combat::dist;
    use crate::game::map::creature::Life;
    let homes: Vec<Vector3d> = m.realm.data.creature_spawns[&m.key.map]
        .iter()
        .filter(|s| s.entries.contains(&entry))
        .map(|s| Vector3d {
            x: s.x,
            y: s.y,
            z: s.z,
        })
        .collect();
    let (_, it) = up(m, entry);
    let here = m.creature(it).unwrap().home;
    stand(m, &all[..1], here);
    let alone = fells(m, it, all[0]);
    let now = m.now;
    if let Some(Life::Dead { respawn_at, .. }) = m.creature_mut(it).map(|c| &mut c.life) {
        *respawn_at = now;
    }
    ai::update_dead(m);
    let (_, it) = up(m, entry);
    let here = m.creature(it).unwrap().home;
    let far = homes
        .iter()
        .copied()
        .max_by(|a, b| dist(*a, here).total_cmp(&dist(*b, here)))
        .expect("a place");
    stand(m, all, far);
    let crowded = fells(m, it, all[0]);
    m.now += FIFTEEN_SECONDS;
    ai::update_dead(m);
    let back = m
        .creatures
        .iter()
        .filter(|(_, c)| c.entry == entry && c.alive())
        .count();
    (alone, crowded, homes.len(), back)
}

/// Lakota'mani on the real world, as a chain run has it: her pool keeps
/// her at one of four places hundreds of yards apart. Killed with one by
/// her she comes back at her own time (413 s); with three by another of
/// her places, none where she fell, fifteen seconds after her death, one
/// of her, where her pool puts her.
#[tokio::test]
#[ignore = "extended"]
async fn lakotamani_with_three_by_her_places_comes_back_in_fifteen_seconds() {
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let (_realm, _clients, all, map) = real_world(chain_run(), Race::Tauren, 3).await;
    let (alone, crowded, places, back) = map
        .query(move |m| named_twice(m, LAKOTAMANI, &all))
        .await
        .unwrap();
    assert_eq!(places, 4);
    assert_eq!(alone, Duration::from_secs(413), "her own time");
    assert_eq!(crowded, FIFTEEN_SECONDS);
    assert_eq!(back, 1, "one of her, fifteen seconds on");
}

/// With the defaults she keeps her own time, three by her places or
/// thirty: the Barrens are no starting area.
#[tokio::test]
#[ignore = "extended"]
async fn lakotamani_keeps_her_own_time_by_default() {
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let mut cfg = harness::test_config();
    cfg.nav_dir = Some(harness::real_data("nav"));
    cfg.terrain_dir = Some(harness::real_data("terrain"));
    let (_realm, _clients, all, map) = real_world(cfg, Race::Tauren, 6).await;
    let (alone, crowded, _, back) = map
        .query(move |m| named_twice(m, LAKOTAMANI, &all))
        .await
        .unwrap();
    assert_eq!(alone, Duration::from_secs(413));
    assert_eq!(crowded, Duration::from_secs(413));
    assert_eq!(back, 0, "still dead fifteen seconds on");
}

/// The named elites of a chain run (`named_ranks = [1]`), on the real
/// world: Vagash of the one spawn, and Hogger, whose pool keeps him at one
/// of five places. Each keeps his own time (180 s) with one by him, and
/// comes back fifteen seconds after his death with three by his places.
#[tokio::test]
#[ignore = "extended"]
async fn vagash_and_hogger_come_back_in_fifteen_seconds_with_their_rank_listed() {
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let (_realm, _clients, all, map) = real_world(chain_run(), Race::Human, 3).await;
    let (vagash, hogger) = map
        .query(move |m| {
            (
                named_twice(m, VAGASH, &all),
                named_twice(m, HOGGER, &all),
            )
        })
        .await
        .unwrap();
    for (name, (alone, crowded, places, back), has) in
        [("Vagash", vagash, 1), ("Hogger", hogger, 5)]
    {
        assert_eq!(places, has, "{name}'s places");
        assert_eq!(alone, THREE_MINUTES, "{name}'s own time");
        assert_eq!(crowded, FIFTEEN_SECONDS, "{name}");
        assert_eq!(back, 1, "one {name}, fifteen seconds on");
    }
}

/// Tirisfal's Doom Weed on the real world: fifty places, nine up at a
/// time, and nine to the census: each place its share of what its pool
/// keeps up, the fifty shares nine between them.
#[tokio::test]
#[ignore = "extended"]
async fn tirisfals_doom_weed_counts_as_the_nine_its_pool_keeps_up() {
    use crate::game::map::pools::{Member, Upkeep};
    if crate::game::data::load::real_data().is_none() {
        return;
    }
    let (_realm, _clients, _all, map) = real_world(chain_run(), Race::Undead, 1).await;
    let (places, up, shares) = map
        .query(|m| {
            let upkeep = Upkeep::of(m);
            let data = &m.realm.data;
            let rows: Vec<u32> = data.gameobject_spawns[&0]
                .iter()
                .filter(|o| o.entry == DOOM_WEED)
                .map(|o| o.guid)
                .collect();
            let shares: f64 = rows
                .iter()
                .map(|g| upkeep.share(&data.scripts, Member::Object(*g)))
                .sum();
            let up = m
                .gameobjects
                .iter()
                .filter(|(_, o)| o.entry == DOOM_WEED)
                .count();
            (rows.len(), up, shares)
        })
        .await
        .unwrap();
    assert_eq!((places, up), (50, 9));
    assert!((shares - 9.0).abs() < 1e-6, "{shares}");
}
