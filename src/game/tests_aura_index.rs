//! What the map keeps so that its update's looks at auras, pets and
//! charges cost by what is due or out, not by how many creatures there
//! are (`map::aura_index`, `Map::pets`, `Map::charging`): each finds what
//! a look through every creature would, in its order, and what was due on
//! an update before is done on that update still.

use std::time::Duration;

use wow_world_messages::Guid;
use wow_world_messages::vanilla::*;

use crate::game::data::spells::{
    CUSTOM_POSITIVE, CUSTOM_SINGLE_TARGET_AURA, SpellDuration, SpellEffect, SpellTemplate,
};
use crate::game::map::pets::{self, Kind, PetState};
use crate::game::map::{Map, aura_index, auras, charge, combat};
use crate::game::tests_p3_combat::{BRUTE, setup_with, spawn};
use crate::game::tests_p3_entity::on;
use crate::game::tests_p3_spells_kit::pass;

/// An aura that stays; one of two seconds; a pulse every five seconds that
/// casts the mark on its unit, and the mark.
const STILL: u32 = 98_100;
const BRIEF: u32 = 98_101;
const PULSE: u32 = 98_102;
const MARK: u32 = 98_103;
/// An aura its caster holds on one target at a time.
const HEX: u32 = 98_104;
const TWO_SECONDS: u32 = 981;

fn spell(id: u32, aura: u32, amplitude: u32, trigger: u32, duration: u32) -> SpellTemplate {
    let mut s = SpellTemplate {
        id,
        name: format!("Spell {id}"),
        equipped_item_class: -1,
        duration_index: duration,
        custom_flags: CUSTOM_POSITIVE,
        ..Default::default()
    };
    s.effects[0] = SpellEffect {
        effect: 6,
        aura,
        amplitude,
        trigger_spell: trigger,
        target_a: 1,
        ..Default::default()
    };
    s
}

fn data() -> crate::game::data::GameData {
    let mut d = crate::game::tests_p3_combat::data();
    d.spells.durations.insert(
        TWO_SECONDS,
        SpellDuration {
            base: 2000,
            per_level: 0,
            max: 2000,
        },
    );
    let mut hex = spell(HEX, auras::AURA_DUMMY, 0, 0, 0);
    hex.custom_flags |= CUSTOM_SINGLE_TARGET_AURA;
    for s in [
        hex,
        spell(STILL, auras::AURA_DUMMY, 0, 0, 0),
        spell(BRIEF, auras::AURA_DUMMY, 0, 0, TWO_SECONDS),
        spell(PULSE, auras::AURA_PERIODIC_TRIGGER_SPELL, 5000, MARK, 0),
        spell(MARK, auras::AURA_DUMMY, 0, 0, 0),
    ] {
        d.spells.spells.insert(s.id, s);
    }
    d
}

fn put(m: &mut Map, target: Guid, id: u32) {
    put_from(m, target, target, id);
}

fn put_from(m: &mut Map, caster: Guid, target: Guid, id: u32) {
    let s = m.realm.data.spells.spells[&id].clone();
    auras::apply_spell(m, caster, target, &s, &[(0, 0)], auras::Context::default())
        .expect("put on");
}

fn has(m: &Map, g: Guid, id: u32) -> bool {
    auras::auras(m, g).is_some_and(|a| a.has_spell(id))
}

/// The creatures with an aura due by now, as a look through every one
/// finds them.
fn due_by_scan(m: &Map) -> Vec<Guid> {
    let now = m.now;
    m.creatures
        .iter()
        .filter(|(_, c)| auras::any_due(&c.auras, now))
        .map(|(_, c)| c.guid)
        .collect()
}

/// The index against a look through every creature: nothing kept of a
/// creature is out of date, and those due by now are those a look finds,
/// in its order. Its other readings check themselves against such a look
/// in a debug build, as the tests are.
fn agrees(m: &mut Map) {
    aura_index::sync(m);
    assert_eq!(aura_index::stale(m), None);
    let now = m.now;
    let due: Vec<Guid> = aura_index::due(m, now)
        .into_iter()
        .map(|(_, g)| g)
        .collect();
    assert_eq!(due, due_by_scan(m), "those due");
    let with: Vec<Guid> = m
        .creatures
        .iter()
        .filter(|(_, c)| !c.auras.is_empty())
        .map(|(_, c)| c.guid)
        .collect();
    assert_eq!(aura_index::with_auras(m), with, "those with auras");
    aura_index::single_targets(m);
    aura_index::area_sources(m, |_| true);
    aura_index::anxious(m, |_| true);
}

/// Thirty creatures stand under an aura that stays, one of them under one
/// of two seconds too and another under a pulse. The update gives a turn
/// to none while nothing is due, where it looked at all thirty each time;
/// the two-second aura ends on the update its time comes, and the pulse
/// marks its creature on the update its tick comes, as before.
#[tokio::test]
async fn the_aura_update_takes_only_the_creatures_with_an_aura_due() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let brutes: Vec<Guid> = (0..30).map(|_| spawn(m, ga, BRUTE, 20, 3.0)).collect();
        for g in &brutes {
            put(m, *g, STILL);
        }
        let (brief, pulsing) = (brutes[3], brutes[7]);
        put(m, brief, BRIEF);
        put(m, pulsing, PULSE);
        agrees(m);
        assert_eq!(m.aura_index.timed(), 2, "two have an aura with a time");
        let turns = |m: &Map| m.aura_index.turns();
        let before = turns(m);
        for _ in 0..39 {
            pass(m, 50);
        }
        pass(m, 49);
        assert_eq!(turns(m), before, "nothing due for 1.999 s: no turn");
        assert!(has(m, brief, BRIEF));
        agrees(m);
        pass(m, 1);
        assert!(!has(m, brief, BRIEF), "it ends at its two seconds");
        assert_eq!(turns(m), before + 1, "one turn, its own");
        agrees(m);
        assert_eq!(m.aura_index.timed(), 1);
        pass(m, 2999);
        assert!(!has(m, pulsing, MARK));
        assert_eq!(turns(m), before + 1);
        pass(m, 1);
        assert!(has(m, pulsing, MARK), "the pulse's tick at five seconds");
        assert_eq!(turns(m), before + 2);
        pass(m, 5000);
        assert_eq!(turns(m), before + 3, "and its next, five seconds on");
        // Every one still stands under its aura that stays.
        assert!(brutes.iter().all(|g| has(m, *g, STILL)));
        agrees(m);
    })
    .await;
}

/// What is kept of a creature follows its auras through all that changes
/// them: one put on, put on again, taken off, its creature's death, its
/// creature's going from the map (let go as its time comes) and one that
/// arrives with auras.
#[tokio::test]
async fn the_index_follows_a_creatures_auras_through_their_changes() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let [a, b, c, d] = [0; 4].map(|_| spawn(m, ga, BRUTE, 20, 3.0));
        agrees(m);
        assert_eq!(m.aura_index.timed(), 0);
        // Put on, and put on again a second later: due two seconds from
        // then.
        put(m, a, BRIEF);
        agrees(m);
        pass(m, 1000);
        put(m, a, BRIEF);
        agrees(m);
        pass(m, 1000);
        assert!(has(m, a, BRIEF), "put on again, it lasts from then");
        agrees(m);
        // Taken off.
        auras::remove_where(m, a, |h| h.spell == BRIEF);
        agrees(m);
        assert_eq!(m.aura_index.timed(), 0);
        // Its creature dies.
        put(m, b, BRIEF);
        put(m, b, PULSE);
        agrees(m);
        combat::kill(m, ga, b);
        agrees(m);
        assert_eq!(m.aura_index.timed(), 0, "the dead one's went with it");
        // Its creature goes from the map: let go as its time comes.
        put(m, c, BRIEF);
        agrees(m);
        m.remove_creature(c);
        agrees(m);
        pass(m, 2000);
        agrees(m);
        assert_eq!(m.aura_index.timed(), 0);
        // One that arrives with auras.
        put(m, d, BRIEF);
        let arriving = m.remove_creature(d).expect("it was here");
        m.add_creature(arriving);
        agrees(m);
        assert_eq!(m.aura_index.timed(), 1);
        pass(m, 2000);
        assert!(!has(m, d, BRIEF), "it ends at its time");
        agrees(m);
    })
    .await;
}

/// Of three creatures under auras, the one under an aura its caster holds
/// on one target at a time is the one the single-target auras' look goes
/// to: put on another, the first one's ends, as it did when the look went
/// through every creature with auras.
#[tokio::test]
async fn a_single_target_aura_put_on_another_ends_on_the_first() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let mut brutes: Vec<Guid> = (0..3).map(|_| spawn(m, ga, BRUTE, 20, 3.0)).collect();
        brutes.sort_by_key(|g| m.creature_by_guid[g]);
        let [x, y, z] = brutes[..] else {
            unreachable!()
        };
        for g in [x, y, z] {
            put(m, g, STILL);
        }
        assert!(aura_index::single_targets(m).is_empty());
        put_from(m, ga, y, HEX);
        agrees(m);
        assert_eq!(aura_index::single_targets(m), [y]);
        put_from(m, ga, x, HEX);
        assert!(has(m, x, HEX) && !has(m, y, HEX), "it moved to the new one");
        agrees(m);
        assert_eq!(aura_index::single_targets(m), [x]);
        assert_eq!(aura_index::with_auras(m), [x, y, z]);
        // Its caster gone from the world, it ends.
        crate::game::map::spells::single_target::caster_gone(m, ga);
        assert!(!has(m, x, HEX) && has(m, x, STILL));
        agrees(m);
        assert!(aura_index::single_targets(m).is_empty());
    })
    .await;
}

/// The update's walk stands for one through every creature that has auras
/// as it begins, in key order. So an aura that comes due on a creature
/// while the walk goes (put there by another's turn) is seen to on the
/// same update if its creature had auras before and comes later in the
/// order, and on the next if it had none or its turn is past.
#[tokio::test]
async fn an_aura_due_on_a_creature_further_on_is_seen_to_on_the_same_update() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let mut brutes: Vec<Guid> = (0..5).map(|_| spawn(m, ga, BRUTE, 20, 3.0)).collect();
        brutes.sort_by_key(|g| m.creature_by_guid[g]);
        let [first, before, bare, later, _] = brutes[..] else {
            unreachable!()
        };
        put(m, before, STILL);
        put(m, later, STILL);
        put(m, first, BRIEF);
        m.now += Duration::from_millis(2000);
        let now = m.now;
        // An aura of `g`'s, due at once.
        let due_now = |m: &mut Map, g: Guid| {
            let a = auras::auras_mut(m, g).expect("a unit");
            a.holders[0].expires = Some(now);
        };
        let due = aura_index::due(m, now);
        assert_eq!(due.iter().map(|(_, g)| *g).collect::<Vec<_>>(), [first]);
        let mut walk = aura_index::Walk::begin(m, due);
        assert_eq!(walk.next(m, now), Some(first));
        // In its turn: one further on that had an aura, one that had none.
        due_now(m, later);
        put(m, bare, BRIEF);
        due_now(m, bare);
        assert_eq!(walk.next(m, now), Some(later), "the one that had auras");
        // In that one's turn: one whose turn is past.
        due_now(m, before);
        assert_eq!(walk.next(m, now), None);
        walk.end(m, now);
        // The turns above were given, not taken: the next update sees to
        // all four, the two passed over among them.
        assert!(has(m, bare, BRIEF) && has(m, before, STILL));
        pass(m, 0);
        assert!(!has(m, bare, BRIEF) && !has(m, before, STILL));
        assert!(!has(m, first, BRIEF) && !has(m, later, STILL));
        agrees(m);
    })
    .await;
}

/// When the first of a unit's auras is due is when something of them is
/// due, and not before: an end, a tick, crowd control's break or roll.
#[tokio::test]
async fn the_first_due_is_when_anything_is_due() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let g = spawn(m, ga, BRUTE, 20, 3.0);
        let now = m.now;
        let ms = Duration::from_millis;
        assert_eq!(auras::first_due(auras::auras(m, g).unwrap()), None);
        put(m, g, STILL);
        assert_eq!(auras::first_due(auras::auras(m, g).unwrap()), None);
        put(m, g, PULSE);
        put(m, g, BRIEF);
        let a = auras::auras_mut(m, g).unwrap();
        assert_eq!(auras::first_due(a), Some(now + ms(2000)), "the end");
        a.holders[2].expires = Some(now + ms(9000));
        assert_eq!(auras::first_due(a), Some(now + ms(5000)), "the tick");
        a.holders[0].heartbeat = Some(crate::game::map::spells::heartbeat::Heartbeat {
            break_at: Some(now + ms(4000)),
            next_check: Some(now + ms(3000)),
            hit_chance: 0,
            player_delay: None,
            rate: 1.0,
        });
        assert_eq!(auras::first_due(a), Some(now + ms(3000)), "the roll");
        a.holders[0].heartbeat.as_mut().unwrap().next_check = None;
        assert_eq!(auras::first_due(a), Some(now + ms(4000)), "the break");
        let first = auras::first_due(a).unwrap();
        assert!(!auras::any_due(a, first - ms(1)) && auras::any_due(a, first));
    })
    .await;
}

/// The map's pets are those a look through every creature finds, in its
/// order: one summoned, one charmed where it stands, a creature's own;
/// and one let go is let go of.
#[tokio::test]
async fn the_maps_pets_are_those_a_look_through_every_creature_finds() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let scan = |m: &Map| -> Vec<Guid> {
            m.creatures
                .iter()
                .filter(|(_, c)| c.pet.is_some())
                .map(|(_, c)| c.guid)
                .collect()
        };
        let kept = |m: &mut Map| m.pets_where(|c| c.pet.is_some(), |_, c| c.guid);
        let [wild, charmed, master] = [0; 3].map(|_| spawn(m, ga, BRUTE, 20, 3.0));
        assert!(kept(m).is_empty() && m.pets.is_empty());
        // One that arrives as a creature's pet.
        let at = m.players[&ga].position();
        let t = m.realm.data.creature_template(BRUTE).cloned().unwrap();
        let counter = m.next_creature_counter;
        m.next_creature_counter += 1;
        let mut c = crate::game::map::creature::Creature::new(
            crate::game::guid::unit(BRUTE, counter | 0x80_0000),
            &t,
            20,
            at,
            0.0,
        );
        c.owner = Some(master);
        c.pet = Some(Box::new(PetState::new(Kind::Demon, master, m.now)));
        let own = m.add_creature(c.with_base());
        assert_eq!(kept(m), scan(m));
        assert_eq!(kept(m), [own]);
        assert_eq!(pets::pet_of(m, master), Some(own), "a creature's pet");
        assert_eq!(pets::pet_of(m, wild), None);
        // One charmed where it stands.
        pets::charmed(m, ga, charmed, false);
        assert!(m.creature(charmed).unwrap().pet.is_some(), "charmed");
        assert_eq!(kept(m), scan(m));
        assert_eq!(kept(m).len(), 2);
        // The update gives each its turn and lets go of none.
        pets::update(m);
        assert_eq!(kept(m), scan(m));
        // Let go, it is no pet, and the next look lets go of it.
        pets::uncharmed(m, ga, charmed);
        assert!(m.creature(charmed).unwrap().pet.is_none(), "let go");
        assert_eq!(kept(m), [own]);
        assert!(!m.pets.contains(&charmed));
        // Gone from the map, so is the other.
        m.remove_creature(own);
        assert!(kept(m).is_empty() && m.pets.is_empty());
        assert_eq!(pets::pet_of(m, master), None);
    })
    .await;
}

/// A creature on a charge is one the map keeps as charging; it arrives as
/// it did, and is let go of then.
#[tokio::test]
async fn a_creature_on_a_charge_is_kept_until_it_arrives() {
    let (_realm, _a, ga, map) = setup_with(data(), Class::Warrior).await;
    on(&map, move |m| {
        let brute = spawn(m, ga, BRUTE, 20, 20.0);
        let _idle = spawn(m, ga, BRUTE, 20, 25.0);
        assert!(m.charging.is_empty());
        charge::start(m, brute, ga, false);
        assert!(charge::charging(m, brute), "it charges");
        assert!(m.charging.contains(&brute));
        let from = m.creature(brute).unwrap().position;
        // On its way, an update later.
        m.now += Duration::from_millis(50);
        charge::update(m);
        assert!(charge::charging(m, brute) && m.charging.contains(&brute));
        // It arrives, and the look after lets go of it.
        m.now += Duration::from_secs(5);
        charge::update(m);
        assert!(!charge::charging(m, brute), "arrived");
        let at = m.creature(brute).unwrap().position;
        assert!(combat::dist(from, at) > 10.0, "it ran: {from:?} to {at:?}");
        charge::update(m);
        assert!(m.charging.is_empty());
    })
    .await;
}
