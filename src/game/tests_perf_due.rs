//! The map's update by what is due (docs/PERFORMANCE.md, "By what is
//! due"): the despawns' index (`event_ai::Despawns`), the creatures short
//! of health or mana (`Map::short`) and the leash clocks' holders, which
//! the update reads where it looked through every creature. A despawn
//! still comes on the update it did and health at the time it did, each
//! index is what the creatures have through every change to one, and no
//! creature with nothing waiting is looked at.

use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::*;

use crate::game::data::CreatureSpawn;
use crate::game::map::Map;
use crate::game::map::event_ai::{self, Despawns};
use crate::game::map::scripts;
use crate::game::tests_p3_combat::{BRUTE, START, data, setup_with, spawn};
use crate::game::tests_p3_entity::on;

/// The index against a look through every creature.
#[track_caller]
fn same(m: &Map, what: &str) {
    let all = Despawns::looked_up(m);
    assert!(
        m.despawns.same(&all),
        "{what}: the index has {:?}, the creatures {all:?}",
        m.despawns
    );
}

/// `summoner` summons one of its own kind beside it, to go after `secs` as
/// despawn type `kind` has it.
fn summon(m: &mut Map, summoner: Guid, secs: u64, kind: i32) -> Guid {
    let c = m.creature(summoner).unwrap();
    let (at, entry) = (c.position, c.entry);
    scripts::summon(
        m,
        summoner,
        entry,
        Vector3d {
            x: at.x + 2.0,
            ..at
        },
        0.0,
        Some((Duration::from_secs(secs), kind)),
    )
    .expect("summoned")
}

/// The update's despawns as of `at`, the map's own time put back after.
fn despawns_at(m: &mut Map, at: std::time::Instant) {
    let now = std::mem::replace(&mut m.now, at);
    event_ai::update_despawns(m);
    m.now = now;
}

/// A summon's timer and a script's put-off despawn come on the first
/// update at or past their time, not the one before, as when the update
/// looked through every creature for them; and with a crowd about that
/// has nothing waiting, the update looks at no creature until one is due.
#[tokio::test]
async fn a_despawn_comes_on_its_update_and_nothing_else_is_looked_at() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let crowd: Vec<Guid> = (0..300)
            .map(|i| spawn(m, ga, BRUTE, 5, 200.0 + i as f32))
            .collect();
        let summoner = spawn(m, ga, BRUTE, 5, 4.0);
        let looked = m.despawns.looked;
        for _ in 0..5 {
            event_ai::update_despawns(m);
        }
        assert_eq!(m.despawns.looked, looked, "nothing waits: none looked at");

        // A summon for a minute, and a despawn a script puts off two.
        let now = m.now;
        let timed = summon(m, summoner, 60, 0);
        let put_off = crowd[7];
        event_ai::set_script_despawn(m, put_off, Some((now + Duration::from_secs(120), None)));
        assert_eq!(m.despawns.waiting(), (1, 1, 0));
        let ms = Duration::from_millis(1);
        despawns_at(m, now + Duration::from_secs(60) - ms);
        assert!(m.creature(timed).is_some(), "not before its time");
        assert_eq!(m.despawns.looked, looked, "waiting, not due: none looked at");
        despawns_at(m, now + Duration::from_secs(60));
        assert!(m.creature(timed).is_none(), "gone at its time");
        assert_eq!(m.despawns.looked, looked + 1, "the one due");

        despawns_at(m, now + Duration::from_secs(120) - ms);
        assert!(m.creature(put_off).is_some(), "the script's: not before");
        despawns_at(m, now + Duration::from_secs(120));
        assert!(m.creature(put_off).is_none(), "the script's: at its time");
        assert_eq!(m.despawns.looked, looked + 2);
        assert_eq!(m.despawns.waiting(), (0, 0, 0));
        same(m, "at the end");
    })
    .await;
}

/// Several due in one update go in the order a look through every
/// creature found them, their keys', whatever their times' order (the
/// update's own check, in a debug build, is against that look).
#[tokio::test]
async fn despawns_due_together_go_in_the_creatures_order() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let summoner = spawn(m, ga, BRUTE, 5, 4.0);
        let now = m.now;
        // The later a summon, the sooner its time.
        let summons: Vec<Guid> = (0..6).map(|i| summon(m, summoner, 60 - i, 0)).collect();
        despawns_at(m, now + Duration::from_secs(57));
        let left: Vec<bool> = summons.iter().map(|g| m.creature(*g).is_some()).collect();
        assert_eq!(left, [true, true, true, false, false, false]);
        despawns_at(m, now + Duration::from_secs(61));
        assert!(summons.iter().all(|g| m.creature(*g).is_none()));
        same(m, "all gone");
    })
    .await;
}

/// The index is what the creatures have after each thing that sets, moves
/// or clears a despawn: a summon arriving with its time, the setters, a
/// fight's end and a death starting a time again, a creature leaving the
/// map, a spawn's respawn, and a guardian and its summoner's going.
#[tokio::test]
async fn the_despawns_index_is_what_the_creatures_have_through_every_change() {
    use crate::game::tests_pets::{IMP, SUMMON_IMP, WOLF, place_in};
    let mut d = crate::game::tests_pets::data();
    d.creature_spawns.entry(0).or_default().push(CreatureSpawn {
        guid: 61,
        entries: vec![WOLF],
        map: 0,
        x: START.0 + 3.0,
        y: START.1,
        z: START.2,
        respawn_min: 300,
        respawn_max: 300,
        ..Default::default()
    });
    let realm = crate::game::harness::realm_with(d);
    let (_w, gw, map) =
        crate::game::tests_pets::enter(&realm, "W", "Warlock", Race::Human, Class::Warlock).await;
    on(&map, move |m| {
        let now = m.now;
        let secs = Duration::from_secs;
        let summoner = place_in(m, gw, WOLF, 0x70_0200, 10.0);
        same(m, "at the start");

        // A summon arrives with its time; the setter moves and clears it.
        let s = summon(m, summoner, 60, 0);
        assert_eq!(m.despawns.waiting(), (0, 1, 0));
        same(m, "a summon arrived");
        event_ai::set_despawn_at(m, s, Some(now + secs(5)));
        event_ai::set_despawn_at(m, s, Some(now + secs(5)));
        assert_eq!(m.despawns.waiting(), (0, 1, 0), "moved, not added");
        same(m, "its time moved");
        event_ai::set_despawn_at(m, s, None);
        assert_eq!(m.despawns.waiting(), (0, 0, 0));
        same(m, "its time cleared");

        // A script's despawn: set, moved, cleared.
        event_ai::set_script_despawn(m, s, Some((now + secs(9), None)));
        event_ai::set_script_despawn(m, s, Some((now + secs(3), Some(secs(30)))));
        assert_eq!(m.despawns.waiting(), (1, 0, 0));
        same(m, "a script's despawn moved");
        event_ai::set_script_despawn(m, s, None);
        same(m, "a script's despawn cleared");

        // A fight's end starts a waiting summon's time again; a death
        // starts one timed from it.
        let waits = summon(m, summoner, 60, 1);
        event_ai::set_despawn_at(m, waits, None);
        crate::game::map::ai::attacked(m, waits, gw);
        event_ai::combat_stopped(m, waits, false);
        assert!(event_ai::scripted(m, waits).is_some_and(|s| s.despawn_at().is_some()));
        same(m, "a fight's end");
        let from_death = summon(m, summoner, 60, 6);
        assert_eq!(event_ai::scripted(m, from_death).unwrap().despawn_at(), None);
        crate::game::map::combat::deal_damage(m, gw, from_death, 10_000_000);
        assert!(event_ai::scripted(m, from_death).is_some_and(|s| s.despawn_at().is_some()));
        same(m, "a death");

        // One leaves the map with its time waiting.
        let (_, timers, _) = m.despawns.waiting();
        m.remove_creature(waits);
        assert_eq!(m.despawns.waiting(), (0, timers - 1, 0));
        same(m, "a creature left");

        // A spawn with a despawn put off and a time of its own dies and
        // comes back: its old life's are gone with it.
        let spawned = crate::game::guid::unit(WOLF, 61);
        assert!(m.creature(spawned).is_some(), "the spawn");
        event_ai::set_script_despawn(m, spawned, Some((now + secs(600), None)));
        event_ai::set_despawn_at(m, spawned, Some(now + secs(600)));
        same(m, "a spawn's");
        crate::game::map::ai::respawn_forced(m, spawned, true);
        assert!(m.creature(spawned).is_some_and(|c| c.alive()), "back");
        same(m, "a spawn respawned");
        assert_eq!(
            m.despawns.waiting(),
            (0, timers - 1, 0),
            "its old life's went with it"
        );

        // A creature's guardian arrives one; its summoner gone, it goes at
        // the next update.
        crate::game::map::spells::cast_triggered(m, summoner, SUMMON_IMP, None);
        let imp = m
            .creatures
            .iter()
            .map(|(_, c)| c)
            .find(|c| c.entry == IMP)
            .map(|c| c.guid)
            .expect("the imp");
        assert!(event_ai::scripted(m, imp).is_some_and(|s| s.guardian()));
        assert_eq!(m.despawns.waiting().2, 1);
        same(m, "a guardian arrived");
        event_ai::set_guardian(m, imp, false);
        same(m, "no guardian");
        event_ai::set_guardian(m, imp, true);
        same(m, "a guardian again");
        let looked = m.despawns.looked;
        event_ai::update_despawns(m);
        assert!(m.creature(imp).is_some(), "its summoner here, it stays");
        assert_eq!(m.despawns.looked, looked + 1, "the guardian alone");
        m.remove_creature(summoner);
        same(m, "the summoner left");
        event_ai::update_despawns(m);
        assert!(m.creature(imp).is_none(), "orphaned, it goes");
        assert_eq!(m.despawns.waiting().2, 0);
        same(m, "at the end");
    })
    .await;
}

/// A time set past the setters (the index left out) is refused by the
/// update's check in a debug build, on the update after, long before the
/// time would have been missed.
#[cfg(debug_assertions)]
#[tokio::test]
async fn a_despawn_time_the_index_lacks_is_refused_at_the_next_update() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    let refused = on(&map, move |m| {
        let brute = spawn(m, ga, BRUTE, 5, 4.0);
        let at = m.now + Duration::from_secs(3_600);
        // As code that reached the field past `set_despawn_at` would.
        event_ai::scripted_mut(m, brute)
            .unwrap()
            .arrives_despawning_at(Some(at));
        let refused =
            crate::game::supervisor::catch(|| event_ai::update_despawns(m)).is_err();
        // Put right, for the map's own updates after.
        event_ai::scripted_mut(m, brute)
            .unwrap()
            .arrives_despawning_at(None);
        refused
    })
    .await;
    assert!(refused, "the update's check names the index out of step");
}

/// A unit's fields tell their map as its health or mana falls below its
/// maximum, once each time, however the fields are changed: the health
/// lowered, the maximum raised, the mana spent.
#[test]
fn a_units_fields_tell_as_its_health_or_mana_falls_short() {
    use crate::game::fields::*;
    let g = crate::game::guid::unit(BRUTE, 7);
    let mut f = Fields::new(TypeId::Unit, g, BRUTE);
    f.set_u32(UNIT_FIELD_MAXHEALTH, 100);
    f.set_u32(UNIT_FIELD_HEALTH, 100);
    let told = std::sync::Arc::new(FellShort::default());
    f.tells_short(told.clone());
    assert!(told.take().is_empty(), "whole: nothing told");
    f.set_u32(UNIT_FIELD_HEALTH, 50);
    assert_eq!(told.take(), [g], "hurt");
    f.set_u32(UNIT_FIELD_HEALTH, 40);
    assert!(told.take().is_empty(), "short already: told once");
    f.set_u32(UNIT_FIELD_HEALTH, 100);
    assert!(!f.below_max() && told.take().is_empty(), "whole again");
    f.set_u32(UNIT_FIELD_MAXHEALTH, 120);
    assert_eq!(told.take(), [g], "its maximum raised over its health");
    f.set_u32(UNIT_FIELD_HEALTH, 120);
    f.set_u32(UNIT_FIELD_MAXPOWER1, 60);
    assert_eq!(told.take(), [g], "mana to regenerate");
    f.set_u32(UNIT_FIELD_POWER1, 60);
    f.set_u32(UNIT_FIELD_POWER1, 10);
    assert_eq!(told.take(), [g], "mana spent");
    // An object that is no unit has neither.
    let mut o = Fields::new(TypeId::GameObject, Guid::new(9), 1);
    o.tells_short(told.clone());
    o.set_u32(OBJECT_FIELD_ENTRY, 2);
    assert!(told.take().is_empty());
}

/// A creature no one sees, hurt by a change to its fields that tells the
/// map nothing else, regenerates as it did when every creature was asked:
/// its time starts at the first update that finds it short, and health
/// comes at that time, not before; and the map keeps only the creatures
/// short, a crowd that is whole not among them.
#[tokio::test]
async fn a_hurt_creature_regenerates_on_its_updates_and_the_whole_are_not_asked() {
    use crate::game::fields::*;
    use crate::game::map::creature_combat::{self, REGEN_EVERY};
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let crowd: Vec<Guid> = (0..300)
            .map(|i| spawn(m, ga, BRUTE, 5, 200.0 + i as f32))
            .collect();
        creature_combat::regenerate(m);
        assert_eq!(m.short.len(), 0, "all whole: none kept");
        let hurt = crowd[42];
        let health = |m: &Map| m.creature(hurt).unwrap().fields.get_u32(UNIT_FIELD_HEALTH);
        let max = m.creature(hurt).unwrap().fields.get_u32(UNIT_FIELD_MAXHEALTH);
        assert!(max >= 30, "health to lose: {max}");
        // A change to its fields and nothing else: no note but their own.
        m.creature_mut(hurt)
            .unwrap()
            .fields
            .set_u32(UNIT_FIELD_HEALTH, 1);
        let now = m.now;
        let at = |m: &mut Map, t: std::time::Instant| {
            let now = std::mem::replace(&mut m.now, t);
            creature_combat::regenerate(m);
            m.now = now;
        };
        at(m, now);
        assert_eq!(m.short.len(), 1, "the one hurt");
        assert_eq!(health(m), 1, "its time starts; nothing yet");
        at(m, now + REGEN_EVERY - Duration::from_millis(1));
        assert_eq!(health(m), 1, "not before its time");
        at(m, now + REGEN_EVERY);
        assert_eq!(health(m), 1 + (max / 3).max(1), "a third at its time");
        for ticks in 2..=4 {
            at(m, now + REGEN_EVERY * ticks);
        }
        assert_eq!(health(m), max, "whole");
        at(m, now + REGEN_EVERY * 5);
        assert_eq!(m.short.len(), 0, "whole again, it is let go");
        // One that comes into the map hurt is kept from its arrival.
        let mut c = m.remove_creature(crowd[43]).unwrap();
        c.fields.set_u32(UNIT_FIELD_HEALTH, 1);
        m.add_creature(c);
        at(m, now + REGEN_EVERY * 5);
        assert_eq!(m.short.len(), 1, "arrived hurt");
    })
    .await;
}

/// The sweep of the leash clocks no creature holds goes through the
/// creatures that were given one (the update's check, in a debug build, is
/// against a look through every creature): a clock two share stays while
/// either holds it, and goes at the sweep after both let go.
#[tokio::test]
async fn a_leash_clock_goes_at_the_sweep_after_its_last_holder_lets_go() {
    use crate::game::map::creature_combat;
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        for i in 0..50 {
            spawn(m, ga, BRUTE, 5, 200.0 + i as f32);
        }
        let (one, two) = (spawn(m, ga, BRUTE, 5, 4.0), spawn(m, ga, BRUTE, 5, 5.0));
        crate::game::map::ai::attacked(m, one, ga);
        crate::game::map::ai::attacked(m, two, ga);
        creature_combat::share_leash(m, two, one);
        let clock = |m: &Map, c: Guid| m.creature(c).and_then(|c| c.engagement.clock());
        assert!(clock(m, one).is_some() && clock(m, one) == clock(m, two));
        let sweep = |m: &mut Map, secs: u64| {
            let now = m.now;
            m.now = now + Duration::from_secs(secs);
            creature_combat::update(m);
            m.now = now;
            m.leashes.counts()
        };
        assert_eq!(sweep(m, 11), (1, 2), "held by both");
        creature_combat::disengaged(m, two);
        assert_eq!(sweep(m, 22), (1, 1), "held by one");
        creature_combat::disengaged(m, one);
        assert_eq!(sweep(m, 33), (0, 0), "held by none: gone");
    })
    .await;
}

/// A flight is over at its time, not the update before, as when every
/// creature was asked while any fled; the map keeps those in a flight and
/// lets go of them after.
#[tokio::test]
async fn a_flight_is_over_at_its_time_and_only_the_fleeing_are_kept() {
    use crate::game::map::creature_combat;
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        for i in 0..50 {
            spawn(m, ga, BRUTE, 5, 200.0 + i as f32);
        }
        let one = spawn(m, ga, BRUTE, 5, 4.0);
        creature_combat::update(m);
        assert!(m.fleeing.is_empty(), "no one flees: none kept");
        let now = m.now;
        crate::game::map::ai::attacked(m, one, ga);
        crate::game::map::ai::flee_from(m, one, ga, Some(Duration::from_secs(3)));
        let flees = |m: &Map| m.creature(one).unwrap().engagement.flee.is_some();
        let at = |m: &mut Map, t: std::time::Instant| {
            let now = std::mem::replace(&mut m.now, t);
            creature_combat::update(m);
            m.now = now;
        };
        at(m, now + Duration::from_secs(3) - Duration::from_millis(1));
        assert!(flees(m), "not before its time");
        assert_eq!(m.fleeing.len(), 1);
        at(m, now + Duration::from_secs(3));
        assert!(!flees(m), "over at its time");
        at(m, now + Duration::from_secs(3));
        assert!(m.fleeing.is_empty(), "let go of");
    })
    .await;
}

/// The real continents with no one on them: next to nothing waits, so
/// the creatures' steps of the update look at next to nothing of their
/// 23,000 and 27,000 creatures (Kalimdor's spawns keep 19 guardians out, and
/// a dozen creatures spawn short of health or mana they don't regenerate).
/// A change that put every spawn in one of these indexes would bring the
/// looks through every creature back by another door.
#[tokio::test]
#[ignore = "extended"]
async fn the_real_continents_at_rest_have_next_to_nothing_waiting() {
    use crate::game::harness;
    let realm = harness::realm_with(harness::load_real(&harness::real_data("db")));
    for id in [0u32, 1] {
        let map = realm.maps.get(&realm, crate::game::map::MapKey::world(id));
        let (creatures, waiting, looked, short, fleeing, calling) = on(&map, move |m| {
            let before = m.despawns.looked;
            for _ in 0..10 {
                event_ai::update_despawns(m);
            }
            crate::game::map::creature_combat::update(m);
            (
                m.creatures.len(),
                m.despawns.waiting(),
                m.despawns.looked - before,
                m.short.len(),
                m.fleeing.len(),
                m.calling.len(),
            )
        })
        .await;
        let (scripts, timers, guardians) = waiting;
        assert!(creatures > 20_000, "map {id}: its spawns are in: {creatures}");
        assert!(
            scripts + timers <= 50 && guardians <= 100,
            "map {id}: {waiting:?} wait"
        );
        assert!(
            looked <= 10 * (guardians + scripts + timers) as u64,
            "map {id}: {looked} creatures looked at in ten updates, {waiting:?} waiting"
        );
        assert!(short <= 100, "map {id}: {short} short of health or mana");
        assert_eq!((fleeing, calling), (0, 0), "map {id}");
    }
}
