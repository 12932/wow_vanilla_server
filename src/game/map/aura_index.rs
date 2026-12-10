//! What the map keeps of its creatures' auras, so that the update's looks
//! at them cost by what is due, not by how many creatures stand under an
//! aura (a continent has thousands that do, asleep, with nothing to tick
//! or end for hours):
//!
//! - a clock: when the first of each creature's auras is due (an end, a
//!   tick, crowd control's break or roll), in a queue by that time, so
//!   [`auras::update`] takes those due and no others;
//! - the creatures with auras at all, for a look that is for any aura;
//! - those under an aura its caster holds on one target at a time, for
//!   the single-target auras' looks (one at every death);
//! - those holding an area aura of their own (a totem's, a pet's), for
//!   the party and pet auras' refresh;
//! - those under Separation Anxiety, for the boss mechanics.
//!
//! Each is what a look at the creature's auras says, kept from the last
//! look. Every change to a creature's auras goes through
//! [`auras::auras_mut`], which notes the creature here as touched (as
//! `Map::add_creature` notes one arriving), and a touched creature is
//! looked at again before the index is next read ([`sync`]). A creature
//! gone is let go as its turn comes. Nothing here changes what an update
//! does or in which order: debug builds check each reading against a look
//! through every creature ([`stale`]), and the aura update's walk against
//! the walk through every creature with auras that it stands for
//! ([`Walk`]).

use std::collections::BTreeSet;
use std::time::Instant;

use ahash::{AHashMap, AHashSet};
use slab::Slab;
use wow_world_messages::Guid;

use crate::game::data::GameData;
use crate::game::map::Map;
use crate::game::map::auras;
use crate::game::map::creature::Creature;

/// What the index keeps of a creature's auras.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Facts {
    /// It has auras.
    any: bool,
    /// When the first of them is due (`auras::first_due`).
    due: Option<Instant>,
    /// It is under a single-target aura.
    single_target: bool,
    /// It holds an area aura of its own.
    area_source: bool,
    /// It is under Separation Anxiety.
    anxious: bool,
}

fn facts(data: &GameData, c: &Creature) -> Facts {
    if c.auras.is_empty() {
        return Facts::default();
    }
    Facts {
        any: true,
        due: auras::first_due(&c.auras),
        single_target: under_single_target(data, c),
        area_source: holds_own_area_aura(data, c),
        anxious: crate::game::map::boss_mechanics::separation_anxious(&c.auras),
    }
}

/// Whether `c` is under an aura its caster holds on one target at a time
/// (`spells::single_target`).
fn under_single_target(data: &GameData, c: &Creature) -> bool {
    c.auras.holders.iter().any(|h| {
        data.spells
            .get(h.spell)
            .is_some_and(crate::game::map::spells::single_target::limited)
    })
}

/// Whether `c` holds an aura it cast itself that goes out to its party or
/// its master: what the area auras' refresh takes from a creature.
fn holds_own_area_aura(data: &GameData, c: &Creature) -> bool {
    c.auras.holders.iter().any(|h| {
        h.caster == c.guid
            && data.spells.get(h.spell).is_some_and(|s| {
                s.effects.iter().any(|e| {
                    e.effect == crate::game::map::spells::EFFECT_APPLY_AREA_AURA_PARTY
                        || e.effect == crate::game::map::pets::EFFECT_APPLY_AREA_AURA_PET
                })
            })
    })
}

#[derive(Debug, Default)]
pub struct AuraIndex {
    /// Creatures whose auras may have changed since they were last looked
    /// at: what is kept of them below may be out of date until [`sync`].
    touched: AHashSet<Guid>,
    /// When the first of a creature's auras is due, for those with one,
    /// and the same in a queue by time.
    due: AHashMap<Guid, Instant>,
    queue: BTreeSet<(Instant, u64)>,
    /// The creatures with auras, and of them those each look is for.
    with: AHashSet<Guid>,
    single_targets: AHashSet<Guid>,
    area_sources: AHashSet<Guid>,
    anxious: AHashSet<Guid>,
    /// While the aura update walks ([`Walk`]): the creatures touched since
    /// it began, and of them those that had auras when first touched, so
    /// stood in the walk through every creature with auras.
    walking: bool,
    walk_touched: AHashSet<Guid>,
    walk_late: Vec<Guid>,
    /// The turns the aura update has given creatures, since the map began.
    turns: u64,
}

impl AuraIndex {
    /// `g`'s auras may change from now (or `g` arrives): it is looked at
    /// again before the index is next read. `had_auras`: whether it has
    /// any yet.
    pub fn touch(&mut self, g: Guid, had_auras: bool) {
        self.touched.insert(g);
        if self.walking && self.walk_touched.insert(g) && had_auras {
            self.walk_late.push(g);
        }
    }

    fn set(&mut self, g: Guid, f: Facts) {
        let old = match f.due {
            Some(t) => self.due.insert(g, t),
            None => self.due.remove(&g),
        };
        if old != f.due {
            if let Some(t) = old {
                self.queue.remove(&(t, g.guid()));
            }
            if let Some(t) = f.due {
                self.queue.insert((t, g.guid()));
            }
        }
        for (set, member) in [
            (&mut self.with, f.any),
            (&mut self.single_targets, f.single_target),
            (&mut self.area_sources, f.area_source),
            (&mut self.anxious, f.anxious),
        ] {
            if member {
                set.insert(g);
            } else {
                set.remove(&g);
            }
        }
    }

    fn facts_of(&self, g: Guid) -> Facts {
        Facts {
            any: self.with.contains(&g),
            due: self.due.get(&g).copied(),
            single_target: self.single_targets.contains(&g),
            area_source: self.area_sources.contains(&g),
            anxious: self.anxious.contains(&g),
        }
    }

    /// How many creatures have an aura with a time to it.
    pub fn timed(&self) -> usize {
        self.due.len()
    }

    /// How many turns the aura update has given creatures since the map
    /// began: what its work goes by.
    pub fn turns(&self) -> u64 {
        self.turns
    }
}

/// The creatures touched since the last look are looked at again: after
/// it the index says what a look through every creature would.
pub fn sync(map: &mut Map) {
    if map.aura_index.touched.is_empty() {
        return;
    }
    let mut touched = std::mem::take(&mut map.aura_index.touched);
    for g in touched.drain() {
        let f = map
            .creature(g)
            .map(|c| facts(&map.realm.data, c))
            .unwrap_or_default();
        map.aura_index.set(g, f);
    }
    // The set's room is kept for the next update's.
    map.aura_index.touched = touched;
}

/// What of the index isn't what a look at the creature says, if anything:
/// the first such creature, in words. Creatures touched and not yet looked
/// at again are passed over ([`sync`] first, for all). A debug build asks
/// at every reading; the tests ask too.
pub fn stale(map: &Map) -> Option<String> {
    let index = &map.aura_index;
    for (_, c) in map.creatures.iter() {
        if index.touched.contains(&c.guid) {
            continue;
        }
        let (has, kept) = (facts(&map.realm.data, c), index.facts_of(c.guid));
        if has != kept {
            return Some(format!(
                "{}: {} (entry {}) has {has:?}, the index {kept:?}: its auras changed, but not \
                 through auras::auras_mut",
                map.key, c.guid, c.entry
            ));
        }
    }
    if index.queue.len() != index.due.len()
        || index
            .due
            .iter()
            .any(|(g, t)| !index.queue.contains(&(*t, g.guid())))
    {
        return Some(format!(
            "{}: the aura clock's queue ({}) isn't its times ({})",
            map.key,
            index.queue.len(),
            index.due.len()
        ));
    }
    None
}

/// The creatures with an aura due by `now`, in key order (as a look
/// through every creature goes), with their keys.
pub fn due(map: &mut Map, now: Instant) -> Vec<(usize, Guid)> {
    sync(map);
    debug_assert_eq!(stale(map), None);
    let mut gone = Vec::new();
    let mut found: Vec<(usize, Guid)> = map
        .aura_index
        .queue
        .range(..=(now, u64::MAX))
        .filter_map(|&(_, g)| {
            let g = Guid::new(g);
            let k = map.creature_by_guid.get(&g).copied();
            if k.is_none() {
                gone.push(g);
            }
            Some((k?, g))
        })
        .collect();
    for g in gone {
        map.aura_index.set(g, Facts::default());
    }
    found.sort_unstable_by_key(|(k, _)| *k);
    found
}

/// The members of `set` that `pred` takes, in key order; those gone from
/// the map are let go.
fn members(
    set: &mut AHashSet<Guid>,
    creatures: &Slab<Creature>,
    by_guid: &AHashMap<Guid, usize>,
    pred: impl Fn(&Creature) -> bool,
) -> Vec<Guid> {
    let mut keys = Vec::with_capacity(set.len());
    set.retain(|g| match by_guid.get(g) {
        Some(&k) => {
            keys.push(k);
            true
        }
        None => false,
    });
    keys.sort_unstable();
    keys.into_iter()
        .filter_map(|k| creatures.get(k))
        .filter(|c| pred(c))
        .map(|c| c.guid)
        .collect()
}

/// What a look through every creature finds of those `pred` takes, in key
/// order: what the readings must find, for debug builds' checks.
fn every(map: &Map, pred: impl Fn(&Creature) -> bool) -> Vec<Guid> {
    map.creatures
        .iter()
        .filter(|(_, c)| pred(c))
        .map(|(_, c)| c.guid)
        .collect()
}

/// The creatures with auras, in key order.
pub fn with_auras(map: &mut Map) -> Vec<Guid> {
    sync(map);
    let found = members(
        &mut map.aura_index.with,
        &map.creatures,
        &map.creature_by_guid,
        |_| true,
    );
    debug_assert_eq!(
        found,
        every(map, |c| !c.auras.is_empty()),
        "{}: a creature has auras unknown to Map::aura_index",
        map.key
    );
    found
}

/// The creatures under a single-target aura, in key order.
pub fn single_targets(map: &mut Map) -> Vec<Guid> {
    sync(map);
    let found = members(
        &mut map.aura_index.single_targets,
        &map.creatures,
        &map.creature_by_guid,
        |_| true,
    );
    debug_assert_eq!(
        found,
        every(map, |c| under_single_target(&map.realm.data, c)),
        "{}: a creature is under a single-target aura unknown to Map::aura_index",
        map.key
    );
    found
}

/// The creatures holding an area aura of their own (one they cast, that
/// goes out to their party or their master) that `pred` takes, in key
/// order.
pub fn area_sources(map: &mut Map, pred: impl Fn(&Creature) -> bool) -> Vec<Guid> {
    sync(map);
    let found = members(
        &mut map.aura_index.area_sources,
        &map.creatures,
        &map.creature_by_guid,
        &pred,
    );
    debug_assert_eq!(
        found,
        every(map, |c| pred(c) && holds_own_area_aura(&map.realm.data, c)),
        "{}: a creature holds an area aura of its own unknown to Map::aura_index",
        map.key
    );
    found
}

/// The creatures under Separation Anxiety that `pred` takes, in key order.
pub fn anxious(map: &mut Map, pred: impl Fn(&Creature) -> bool) -> Vec<Guid> {
    sync(map);
    let found = members(
        &mut map.aura_index.anxious,
        &map.creatures,
        &map.creature_by_guid,
        &pred,
    );
    debug_assert_eq!(
        found,
        every(map, |c| pred(c)
            && crate::game::map::boss_mechanics::separation_anxious(
                &c.auras
            )),
        "{}: a creature is under Separation Anxiety unknown to Map::aura_index",
        map.key
    );
    found
}

/// The aura update's walk through the creatures. It stands for a walk, in
/// key order, through every creature that has auras as the update begins,
/// each asked in its turn whether anything of its auras is due: the walk
/// the update made before the clock. This one gives a turn to those due as
/// it begins, and to those whose auras change while it goes (a tick of
/// one's that puts an aura on another further on, which may be due at
/// once), if they had auras before the change; the others have nothing
/// due when their turn would come, as they had none when the walk began
/// and nothing of theirs has changed. A turn with nothing due does
/// nothing, so the two walks do the same things in the same order, which
/// a debug build checks turn by turn.
pub struct Walk {
    due: std::vec::IntoIter<(usize, Guid)>,
    next_due: Option<(usize, Guid)>,
    /// The key of the last creature given a turn.
    last: Option<usize>,
    #[cfg(debug_assertions)]
    shadow: Shadow,
}

impl Walk {
    /// The walk begins, before the players' turns (which may change a
    /// creature's auras too): `due` is [`due`]'s.
    pub fn begin(map: &mut Map, due: Vec<(usize, Guid)>) -> Self {
        let index = &mut map.aura_index;
        index.walking = true;
        index.walk_touched.clear();
        index.walk_late.clear();
        let mut due = due.into_iter();
        Self {
            next_due: due.next(),
            due,
            last: None,
            #[cfg(debug_assertions)]
            shadow: Shadow::begin(map),
        }
    }

    /// The creature whose turn is next, if any is left.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self, map: &mut Map, now: Instant) -> Option<Guid> {
        // The first, past the last turn, of those touched since the walk
        // began; those it has passed are done with.
        let (last, by_guid) = (self.last, &map.creature_by_guid);
        let late = &mut map.aura_index.walk_late;
        late.retain(|g| by_guid.get(g).is_some_and(|k| last.is_none_or(|l| *k > l)));
        let late = late
            .iter()
            .filter_map(|g| Some((*by_guid.get(g)?, *g)))
            .min_by_key(|(k, _)| *k);
        let (k, g) = match (self.next_due, late) {
            (Some(d), Some(l)) if l.0 < d.0 => l,
            (Some(d), _) => {
                self.next_due = self.due.next();
                d
            }
            (None, l) => l?,
        };
        self.last = Some(k);
        map.aura_index.turns += 1;
        #[cfg(debug_assertions)]
        self.shadow.turn(map, k, g, now);
        let _ = now;
        Some(g)
    }

    /// The walk is over.
    pub fn end(self, map: &mut Map, now: Instant) {
        map.aura_index.walking = false;
        #[cfg(debug_assertions)]
        self.shadow.end(map, now);
        let _ = now;
    }
}

/// The walk through every creature with auras that [`Walk`] stands for,
/// kept beside it in a debug build: each creature it would ask and
/// [`Walk`] passes over must have nothing due as it is passed.
#[cfg(debug_assertions)]
struct Shadow {
    all: Vec<(usize, Guid)>,
    at: usize,
}

#[cfg(debug_assertions)]
impl Shadow {
    fn begin(map: &Map) -> Self {
        Self {
            all: map
                .creatures
                .iter()
                .filter(|(_, c)| !c.auras.is_empty())
                .map(|(k, c)| (k, c.guid))
                .collect(),
            at: 0,
        }
    }

    fn nothing_due(map: &Map, g: Guid, now: Instant) {
        let due = auras::auras(map, g).is_some_and(|a| auras::any_due(a, now));
        assert!(
            !due,
            "{}: {g} has an aura due, and the aura update's walk passed it over",
            map.key
        );
    }

    /// The creature at `k` is given its turn: those before it weren't.
    fn turn(&mut self, map: &Map, k: usize, g: Guid, now: Instant) {
        while let Some(&(key, passed)) = self.all.get(self.at) {
            if key >= k {
                break;
            }
            Self::nothing_due(map, passed, now);
            self.at += 1;
        }
        if self.all.get(self.at).is_some_and(|(key, _)| *key == k) {
            self.at += 1;
        } else {
            // Not one the walk through every creature would ask: its turn
            // must be an idle one.
            Self::nothing_due(map, g, now);
        }
    }

    fn end(mut self, map: &Map, now: Instant) {
        while let Some(&(_, passed)) = self.all.get(self.at) {
            Self::nothing_due(map, passed, now);
            self.at += 1;
        }
    }
}
