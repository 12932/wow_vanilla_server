//! Hyperspawn (`[hyperspawn]`): in the races' starting areas, the faster
//! creatures die in a pocket of the map, the faster they come back, and so
//! do the quest objects there, by the rate they are used at.
//!
//! A pocket is a square of the map `pocket_yards` across (the grid's 50 by
//! default), keyed by where a spawn stands. It keeps a score that each kill
//! adds one to and that decays exponentially over `window_secs`, worked out
//! when it is next touched: a death costs a hash lookup, and nothing is
//! swept. The score over the window is its kills a minute; over the
//! pocket's spawns (counted once per map, of those hyperspawn would speed
//! up), its kills a minute per spawn: ten kills a minute mean more to a
//! pocket of three than to one of thirty. The factor a respawn is divided
//! by is 1 at or under `quiet_rate`, and rises by `gain` for each kill a
//! minute per spawn over it, to `max_factor`; the respawn is never under
//! `floor_secs`, and never longer than its own. A kill that heats a pocket
//! brings its waiting dead forward too: each comes back by what the new
//! factor makes of its respawn from its death (the pocket's list of its
//! dead, no scan). A creature due back while its corpse lies there comes
//! back beside it, a new creature (`ai::update_dead`).
//!
//! The kill rate alone feeds on itself: a few players clearing a camp as
//! it comes back kill faster the faster it comes back. So the factor is
//! capped by the crowd: the living players about the pocket (it and the
//! eight around it) a spawn there. At or under `crowd_quiet`, no faster
//! respawn however fast they kill; over it, at most `crowd_gain` more for
//! each player a spawn over.
//!
//! A hastened creature's corpse holds its respawn back while it has loot
//! or a skin on it, for `loot_wait_secs` at most: a two-second respawn
//! mustn't take a kill's loot from under its looter (wvs respawns a
//! creature in its corpse's place, so a respawn ends the corpse).
//!
//! A named creature (a template with one spawn on its map) is no pocket's:
//! its kills count nowhere and no kill rate hastens it. A crowd waiting on
//! it does: with `named_crowd` living players within `named_yards` of its
//! home when it dies, it comes back `named_secs` after its death, beside
//! its corpse; one already dead and waiting is brought forward as soon as
//! that many stand there. The map keeps the few waiting ones in a list and
//! looks at it once a second ([`named_waiting`]). One the navmesh puts
//! outside the area it stands in is named in `named_also`.

use std::time::{Duration, Instant};

use ahash::{AHashMap, AHashSet};
use wow_world_messages::Guid;
use wow_world_messages::vanilla::Vector3d;

use crate::config::HyperspawnConfig;
use crate::game::data::{CreatureTemplate, GameData, GameObjectTemplate};
use crate::game::fields::{UNIT_DYNAMIC_FLAGS, UNIT_FIELD_FLAGS};
use crate::game::map::Map;
use crate::game::map::death::Death;
use crate::game::map::gameobject::GameObject;

/// A pocket's square on its map.
pub type PocketKey = (i32, i32);

const NPC_FLAG_QUESTGIVER: u32 = crate::game::map::npc::NPC_FLAG_QUESTGIVER;
const GO_CHEST: u8 = 3;
const GO_GOOBER: u8 = 10;
/// A factor at which a pocket counts as hot, for the stats line.
const HOT: f32 = 2.0;
/// How often the named dead waiting are looked at for a crowd about them.
const NAMED_LOOK: Duration = Duration::from_secs(1);

/// A map's hyperspawn state.
#[derive(Debug, Default)]
pub struct Hyperspawn {
    creatures: AHashMap<PocketKey, Pocket>,
    objects: AHashMap<PocketKey, Pocket>,
    /// The spawns each pocket has, worked out at its map's first death in
    /// a hyperspawn area.
    census: Option<Census>,
    /// The area of each spawn's place, once the navmesh has given it.
    areas: AHashMap<(Kind, u32), u32>,
    /// Creatures whose respawn hyperspawn brought forward, until they
    /// respawn: their corpses hold it back while they have loot on them.
    hastened: AHashSet<Guid>,
    /// Each pocket's dead waiting on their respawn: when each died, and
    /// its respawn unhastened. A kill that heats the pocket brings theirs
    /// forward too ([`creature_died`]).
    waiting: AHashMap<PocketKey, Vec<Waiting>>,
    /// The named dead waiting on their respawn, of no pocket: a crowd about
    /// one's home brings its respawn forward ([`named_waiting`]).
    named: Vec<Waiting>,
    /// When the named dead are next looked at.
    named_look: Option<Instant>,
}

/// A dead creature waiting on its respawn, in its pocket.
#[derive(Debug, Clone, Copy)]
struct Waiting {
    g: Guid,
    died: Instant,
    base: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Creature,
    Object,
}

/// A pocket's kills (or uses), decaying.
#[derive(Debug, Default, Clone, Copy)]
struct Pocket {
    score: f64,
    at: Option<Instant>,
}

impl Pocket {
    /// Its score at `now`, decayed over `window` seconds since it was last
    /// touched.
    fn score_at(&self, now: Instant, window: f64) -> f64 {
        self.at.map_or(0.0, |at| {
            let dt = now.saturating_duration_since(at).as_secs_f64();
            self.score * (-dt / window).exp()
        })
    }

    fn add(&mut self, now: Instant, window: f64) {
        self.score = self.score_at(now, window) + 1.0;
        self.at = Some(now);
    }

    /// Kills a minute, as its score has them.
    fn per_minute(&self, now: Instant, window: f64) -> f64 {
        self.score_at(now, window) * 60.0 / window
    }
}

#[derive(Debug)]
struct Census {
    yards: f32,
    creatures: AHashMap<PocketKey, u32>,
    objects: AHashMap<PocketKey, u32>,
    /// Templates with one spawn on the map: named creatures.
    named: AHashSet<u32>,
    /// Those of them hyperspawn may speed up, by their template: each one's
    /// spawn, entry and home.
    named_homes: Vec<(u32, u32, Vector3d)>,
}

fn pocket_of(x: f32, y: f32, yards: f32) -> PocketKey {
    let v = |c: f32| {
        if c.is_finite() {
            (c.clamp(-20_000.0, 20_000.0) / yards).floor() as i32
        } else {
            0
        }
    };
    (v(x), v(y))
}

/// The factor a respawn is divided by, at `per_spawn` kills a minute per
/// spawn of its pocket.
pub fn factor(per_spawn: f64, cfg: &HyperspawnConfig) -> f32 {
    let over = (per_spawn - f64::from(cfg.quiet_rate)).max(0.0);
    let f = 1.0 + over * f64::from(cfg.gain);
    (f as f32).clamp(1.0, cfg.max_factor.max(1.0))
}

/// `base` divided by `factor`, no less than the floor, no more than itself.
/// The most the factor may be for `per_spawn` living players a spawn about
/// a pocket ([`crowd`]).
pub fn crowd_cap(per_spawn: f64, cfg: &HyperspawnConfig) -> f32 {
    let over = (per_spawn - f64::from(cfg.crowd_quiet)).max(0.0);
    (1.0 + over * f64::from(cfg.crowd_gain)).min(f64::from(cfg.max_factor.max(1.0))) as f32
}

/// The living players about pocket `key` (it and the eight around it) a
/// spawn there (`counts`, the census's of their kind).
fn crowd(map: &Map, key: PocketKey, yards: f32, counts: &AHashMap<PocketKey, u32>) -> f64 {
    let near = |k: PocketKey| (k.0 - key.0).abs() <= 1 && (k.1 - key.1).abs() <= 1;
    let players = map
        .players
        .values()
        .filter(|p| p.death == Death::Alive)
        .filter(|p| {
            let at = p.position();
            near(pocket_of(at.x, at.y, yards))
        })
        .count();
    let mut spawns = 0;
    for dx in -1..=1 {
        for dy in -1..=1 {
            spawns += counts.get(&(key.0 + dx, key.1 + dy)).copied().unwrap_or(0);
        }
    }
    players as f64 / f64::from(spawns.max(1))
}

/// Pocket `key`'s factor: its kill rate's ([`factor`]), capped by its
/// crowd's ([`crowd_cap`]).
fn pocket_factor(
    map: &Map,
    key: PocketKey,
    per_minute: f64,
    counts: &AHashMap<PocketKey, u32>,
    h: &HyperspawnConfig,
) -> f32 {
    let spawns = counts.get(&key).copied().unwrap_or(0).max(1);
    factor(per_minute / f64::from(spawns), h).min(crowd_cap(crowd(map, key, h.pocket_yards, counts), h))
}

pub fn hastened(base: Duration, factor: f32, cfg: &HyperspawnConfig) -> Duration {
    let floor = Duration::from_secs_f32(cfg.floor_secs.max(0.0));
    base.div_f32(factor.max(1.0)).max(floor).min(base)
}

/// A creature hyperspawn may speed up, by its template: a normal one
/// (not elite, rare or a boss), no quest giver, no script's.
fn creature_eligible(t: &CreatureTemplate) -> bool {
    t.rank == 0 && t.npc_flags & NPC_FLAG_QUESTGIVER == 0 && t.script_name.is_empty()
}

/// A quest object: a chest with a quest's item in its loot, or a goober a
/// quest uses.
fn quest_object(data: &GameData, t: &GameObjectTemplate) -> bool {
    match t.kind {
        GO_CHEST => data.loot.gameobject.get(&t.data[1]).is_some_and(|l| {
            l.iter().any(|e| {
                if e.min < 0 {
                    data.loot
                        .reference
                        .get(&e.item)
                        .is_some_and(|r| r.iter().any(|x| x.chance < 0.0 && x.min >= 0))
                } else {
                    e.chance < 0.0
                }
            })
        }),
        GO_GOOBER => t.data[1] != 0 && t.data[1] as i32 != -1,
        _ => false,
    }
}

/// The map's census, worked out if it isn't, or its pockets' size changed.
fn census(map: &mut Map, yards: f32) -> &Census {
    if map
        .hyperspawn
        .census
        .as_ref()
        .is_none_or(|c| c.yards != yards)
    {
        let data = map.realm.data.clone();
        let id = map.key.map;
        let mut per_entry: AHashMap<u32, u32> = AHashMap::new();
        let spawns = data
            .creature_spawns
            .get(&id)
            .map_or(&[][..], |v| v.as_slice());
        for s in spawns {
            for e in &s.entries {
                *per_entry.entry(*e).or_default() += 1;
            }
        }
        let named: AHashSet<u32> = per_entry
            .iter()
            .filter(|(_, n)| **n == 1)
            .map(|(e, _)| *e)
            .collect();
        let mut creatures: AHashMap<PocketKey, u32> = AHashMap::new();
        let mut named_homes = Vec::new();
        for s in spawns {
            let Some(e) = s.entries.first().copied() else {
                continue;
            };
            if !data.creature_template(e).is_some_and(creature_eligible) {
                continue;
            }
            if named.contains(&e) {
                let home = Vector3d {
                    x: s.x,
                    y: s.y,
                    z: s.z,
                };
                named_homes.push((s.guid, e, home));
            } else {
                *creatures.entry(pocket_of(s.x, s.y, yards)).or_default() += 1;
            }
        }
        let mut objects: AHashMap<PocketKey, u32> = AHashMap::new();
        for s in data.gameobject_spawns.get(&id).into_iter().flatten() {
            let counts = !s.despawned
                && data
                    .gameobject_templates
                    .get(&s.entry)
                    .is_some_and(|t| quest_object(&data, t));
            if counts {
                *objects.entry(pocket_of(s.x, s.y, yards)).or_default() += 1;
            }
        }
        map.hyperspawn.census = Some(Census {
            yards,
            creatures,
            objects,
            named,
            named_homes,
        });
    }
    map.hyperspawn.census.as_ref().expect("just worked out")
}

/// The area of a spawn's place: the navmesh's (kept once given), else what
/// the map knows of the object's.
fn area_of(
    map: &mut Map,
    kind: Kind,
    spawn: u32,
    at: Vector3d,
    known: Option<(u32, u32)>,
) -> Option<u32> {
    if let Some(a) = map.hyperspawn.areas.get(&(kind, spawn)) {
        return Some(*a);
    }
    if let Some((_, a)) = crate::game::map::world::zone_and_area(map, at) {
        map.hyperspawn.areas.insert((kind, spawn), a);
        return Some(a);
    }
    known.map(|(_, a)| a)
}

/// Whether hyperspawn is on in this map at all.
fn on(map: &Map) -> bool {
    let cfg = &map.cfg.hyperspawn;
    cfg.enabled && !cfg.areas.is_empty() && map.key.instance == 0
}

/// A creature died, its respawn `base` from now and its corpse to lie
/// `corpse`: both as hyperspawn has them. Its kill counts in its pocket if
/// it is one hyperspawn speeds up, in one of its areas.
pub fn creature_died(
    map: &mut Map,
    g: Guid,
    base: Duration,
    corpse: Duration,
) -> (Duration, Duration) {
    if !on(map) {
        return (base, corpse);
    }
    let Some(c) = map.creature(g) else {
        return (base, corpse);
    };
    let summoned = c.summoned_at.is_some()
        || c.owner.is_some()
        || c.pet.is_some()
        || c.scripted.as_deref().is_some_and(|s| s.summoner.is_some());
    let Some(spawn) = c.spawn_guid.filter(|_| !summoned) else {
        return (base, corpse);
    };
    let (entry, home, known) = (c.entry, c.home, c.zone_area);
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    if !map
        .realm
        .data
        .creature_template(entry)
        .is_some_and(creature_eligible)
    {
        return (base, corpse);
    }
    let inside =
        area_of(map, Kind::Creature, spawn, home, known).is_some_and(|a| h.areas.contains(&a));
    // Outside the areas, only a named creature listed as standing in one
    // (`named_also`: where the navmesh gives its place another's id).
    if !inside && !h.named_also.contains(&entry) {
        return (base, corpse);
    }
    let key = pocket_of(home.x, home.y, h.pocket_yards);
    let census = census(map, h.pocket_yards);
    if census.named.contains(&entry) {
        return named_died(map, g, home, base, corpse, h);
    }
    if !inside {
        return (base, corpse);
    }
    let counts = census.creatures.clone();
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let pocket = map.hyperspawn.creatures.entry(key).or_default();
    pocket.add(now, window);
    let per_minute = pocket.per_minute(now, window);
    let f = pocket_factor(map, key, per_minute, &counts, h);
    let wait = Duration::from_secs(h.loot_wait_secs);
    hasten_waiting(map, key, f, h, wait);
    map.hyperspawn.waiting.entry(key).or_default().push(Waiting {
        g,
        died: now,
        base,
    });
    let respawn = hastened(base, f, h);
    if respawn >= base {
        return (base, corpse);
    }
    map.hyperspawn.hastened.insert(g);
    (respawn, corpse.min(respawn.max(wait)))
}

/// The dead of pocket `key` waiting on their respawn, it now at factor `f`:
/// each comes back by what `f` makes of its respawn from its death (now at
/// the soonest), if that is sooner than it has. So a pocket's first kills,
/// at their full time while it was quiet, come back as it heats, not a
/// whole respawn on. The gone, the back, and a corpse whose spawn has come
/// back beside it are dropped.
fn hasten_waiting(map: &mut Map, key: PocketKey, f: f32, h: &HyperspawnConfig, wait: Duration) {
    use crate::game::map::creature::Life;
    let Some(mut list) = map.hyperspawn.waiting.remove(&key) else {
        return;
    };
    let now = map.now;
    list.retain(|w| {
        let Some(c) = map.creature_mut(w.g) else {
            return false;
        };
        let Life::Dead {
            corpse_until,
            respawn_at,
        } = c.life
        else {
            return false;
        };
        if c.spawn_guid.is_none() || respawn_at <= now {
            return false;
        }
        let soon = (w.died + hastened(w.base, f, h)).max(now);
        if soon < respawn_at {
            c.life = Life::Dead {
                corpse_until: corpse_until.min(soon.max(w.died + wait)),
                respawn_at: soon,
            };
            map.hyperspawn.hastened.insert(w.g);
        }
        true
    });
    if !list.is_empty() {
        map.hyperspawn.waiting.insert(key, list);
    }
}

/// The living players within `yards` of `home`: those waiting about a
/// named creature's place. Counted as a pocket's [`crowd`] counts them
/// (every living player, a GM too), by distance, not by pocket.
fn about(map: &Map, home: Vector3d, yards: f32) -> usize {
    map.players
        .values()
        .filter(|p| p.death == Death::Alive)
        .filter(|p| crate::game::map::combat::dist(p.position(), home) <= yards)
        .count()
}

/// A named creature's respawn with a crowd about its home: `named_secs`,
/// never longer than its own.
fn named_respawn(base: Duration, h: &HyperspawnConfig) -> Duration {
    Duration::from_secs_f32(h.named_secs.max(0.0)).min(base)
}

/// A named creature of a hyperspawn area died, its home at `home`: with a
/// crowd about it, it comes back `named_secs` on, its corpse as a hastened
/// one's ([`creature_died`]); without, at its own time, and waits in the
/// map's list for one to gather ([`named_waiting`]).
fn named_died(
    map: &mut Map,
    g: Guid,
    home: Vector3d,
    base: Duration,
    corpse: Duration,
    h: &HyperspawnConfig,
) -> (Duration, Duration) {
    // Its last death's wait, if the list wasn't looked at since it came
    // back under the same GUID.
    map.hyperspawn.named.retain(|w| w.g != g);
    let respawn = named_respawn(base, h);
    if h.named_crowd == 0 || respawn >= base {
        return (base, corpse);
    }
    if about(map, home, h.named_yards) < h.named_crowd as usize {
        let died = map.now;
        map.hyperspawn.named.push(Waiting { g, died, base });
        return (base, corpse);
    }
    map.hyperspawn.hastened.insert(g);
    let wait = Duration::from_secs(h.loot_wait_secs);
    (respawn, corpse.min(respawn.max(wait)))
}

/// The named dead waiting on their normal respawn, looked at once a second
/// (`ai::update_dead` calls this each update: with none waiting, a check of
/// an empty list): one with a crowd about its home now comes back
/// `named_secs` after its death, at once if that is past. Its corpse then
/// lies as one hastened at its death would ([`named_died`]); but one whose
/// time that way is past already lies on, its own time out: ended now, the
/// respawn would take its place, and whatever is left on it.
pub fn named_waiting(map: &mut Map) {
    use crate::game::map::creature::Life;
    if map.hyperspawn.named.is_empty() {
        return;
    }
    let now = map.now;
    if map.hyperspawn.named_look.is_some_and(|at| now < at) {
        return;
    }
    map.hyperspawn.named_look = Some(now + NAMED_LOOK);
    let mut list = std::mem::take(&mut map.hyperspawn.named);
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    // Turned off since they died: they keep their time.
    if !on(map) || h.named_crowd == 0 {
        return;
    }
    let wait = Duration::from_secs(h.loot_wait_secs);
    list.retain(|w| {
        let Some(c) = map.creature(w.g) else {
            return false;
        };
        let Life::Dead {
            corpse_until,
            respawn_at,
        } = c.life
        else {
            return false;
        };
        // Back, or a corpse whose spawn has come back beside it.
        if c.spawn_guid.is_none() || respawn_at <= now {
            return false;
        }
        if about(map, c.home, h.named_yards) < h.named_crowd as usize {
            return true;
        }
        let soon = (w.died + named_respawn(w.base, h)).max(now);
        if soon < respawn_at {
            let cut = soon.max(w.died + wait);
            let corpse_until = if cut > now {
                corpse_until.min(cut)
            } else {
                corpse_until
            };
            if let Some(c) = map.creature_mut(w.g) {
                c.life = Life::Dead {
                    corpse_until,
                    respawn_at: soon,
                };
            }
            map.hyperspawn.hastened.insert(w.g);
        }
        // Brought forward, it waits for nothing more.
        false
    });
    map.hyperspawn.named = list;
}

/// Whether a creature whose respawn is due comes back now: one hyperspawn
/// hastened waits while its corpse lies with loot or a skin on it, or
/// someone looking in it.
/// `g` has respawned beside its corpse: its corpse holds nothing back.
pub fn respawned(map: &mut Map, g: Guid) {
    map.hyperspawn.hastened.remove(&g);
}

pub fn respawn_due(map: &mut Map, g: Guid, corpse_until: Instant) -> bool {
    if !map.hyperspawn.hastened.contains(&g) {
        return true;
    }
    let waits = corpse_until > map.now
        && map.creature(g).is_some_and(|c| {
            !c.despawned
                && (c.fields.get_u32(UNIT_DYNAMIC_FLAGS) & crate::game::map::loot::DYNFLAG_LOOTABLE
                    != 0
                    || c.fields.get_u32(UNIT_FIELD_FLAGS)
                        & crate::game::map::professions::UNIT_FLAG_SKINNABLE
                        != 0
                    || c.loot.as_ref().is_some_and(|l| !l.looters.is_empty()))
        });
    if !waits {
        map.hyperspawn.hastened.remove(&g);
    }
    !waits
}

/// Where a used-up object was, for [`object_used`].
#[derive(Debug, Clone, Copy)]
pub struct Spot {
    pub entry: u32,
    pub spawn: Option<u32>,
    pub at: Vector3d,
    pub zone_area: Option<(u32, u32)>,
}

impl Spot {
    pub fn of(o: &GameObject) -> Self {
        Self {
            entry: o.entry,
            spawn: o.spawn_guid,
            at: o.position,
            zone_area: o.zone_area,
        }
    }
}

/// A spawned object was used up (looted, or used), to come back after
/// `base`: as hyperspawn has it, a quest object in one of its areas
/// counting in its pocket.
pub fn object_used(map: &mut Map, spot: Spot, base: Duration) -> Duration {
    if !on(map) || !map.cfg.hyperspawn.objects {
        return base;
    }
    let Some(spawn) = spot.spawn else {
        return base;
    };
    let data = map.realm.data.clone();
    if !data
        .gameobject_templates
        .get(&spot.entry)
        .is_some_and(|t| quest_object(&data, t))
    {
        return base;
    }
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    if !area_of(map, Kind::Object, spawn, spot.at, spot.zone_area)
        .is_some_and(|a| h.areas.contains(&a))
    {
        return base;
    }
    let key = pocket_of(spot.at.x, spot.at.y, h.pocket_yards);
    let counts = census(map, h.pocket_yards).objects.clone();
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let pocket = map.hyperspawn.objects.entry(key).or_default();
    pocket.add(now, window);
    let per_minute = pocket.per_minute(now, window);
    let f = pocket_factor(map, key, per_minute, &counts, h);
    hastened(base, f, h)
}

/// A pocket's numbers where someone stands, for `.hyperspawn`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    pub spawns: u32,
    pub per_minute: f64,
    /// Living players about the pocket a spawn there ([`crowd`]).
    pub crowd: f64,
    pub factor: f32,
}

/// The creatures' and the quest objects' pockets at `at`.
pub fn reading(map: &mut Map, at: Vector3d) -> (PocketKey, Reading, Reading) {
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    let key = pocket_of(at.x, at.y, h.pocket_yards);
    let census = census(map, h.pocket_yards);
    let (creatures, objects) = (census.creatures.clone(), census.objects.clone());
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let read = |p: Option<&Pocket>, counts: &AHashMap<PocketKey, u32>| {
        let per_minute = p.map_or(0.0, |p| p.per_minute(now, window));
        Reading {
            spawns: counts.get(&key).copied().unwrap_or(0),
            per_minute,
            crowd: crowd(map, key, h.pocket_yards, counts),
            factor: pocket_factor(map, key, per_minute, counts, h),
        }
    };
    (
        key,
        read(map.hyperspawn.creatures.get(&key), &creatures),
        read(map.hyperspawn.objects.get(&key), &objects),
    )
}

/// The named rule's numbers at a named creature's home, for `.hyperspawn`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NamedReading {
    pub entry: u32,
    /// Yards from where the reading was asked to its home.
    pub off: f32,
    /// Living players within `named_yards` of its home ([`about`]).
    pub about: usize,
    /// Whether its death now would be hastened: a crowd about it, in one
    /// of hyperspawn's areas, the rule on.
    pub hastens: bool,
}

/// The named creature whose home is nearest `at`, as the named rule has it
/// now.
pub fn named_reading(map: &mut Map, at: Vector3d) -> Option<NamedReading> {
    use crate::game::map::combat::dist;
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    let (spawn, entry, home) = census(map, h.pocket_yards)
        .named_homes
        .iter()
        .copied()
        .min_by(|a, b| dist(a.2, at).total_cmp(&dist(b.2, at)))?;
    let known = crate::game::map::scripts::creature_of_spawn(map, spawn)
        .and_then(|g| map.creature(g))
        .and_then(|c| c.zone_area);
    let inside = h.named_also.contains(&entry)
        || area_of(map, Kind::Creature, spawn, home, known).is_some_and(|a| h.areas.contains(&a));
    let about = about(map, home, h.named_yards);
    Some(NamedReading {
        entry,
        off: dist(home, at),
        about,
        hastens: on(map) && inside && h.named_crowd > 0 && about >= h.named_crowd as usize,
    })
}

/// `.hyperspawn`: the pocket where `g` stands.
pub fn report(map: &mut Map, g: Guid) -> Option<String> {
    let at = map.players.get(&g)?.position();
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    let area = crate::game::map::world::zone_and_area(map, at)
        .map(|(_, a)| a)
        .or_else(|| map.players.get(&g).map(|p| p.area))
        .unwrap_or(0);
    let name = map
        .realm
        .data
        .area(area)
        .map_or_else(|| "unknown".to_owned(), |a| a.name.clone());
    let state = if !h.enabled {
        "hyperspawn is off"
    } else if map.key.instance != 0 || !h.areas.contains(&area) {
        "not a hyperspawn area"
    } else {
        "a hyperspawn area"
    };
    let (key, c, o) = reading(map, at);
    let five = |r: &Reading| hastened(Duration::from_secs(300), r.factor, h).as_secs_f32();
    let named = named_reading(map, at).map_or_else(String::new, |n| {
        let who = map
            .realm
            .data
            .creature_template(n.entry)
            .map_or("?", |t| t.name.as_str());
        format!(
            " Nearest named: {who} ({}), its home {:.0} yards off, {} living players within \
             {:.0} yards of it ({} hasten it): {}.",
            n.entry,
            n.off,
            n.about,
            h.named_yards,
            h.named_crowd,
            if n.hastens {
                format!("back {:.0} s after its death", h.named_secs)
            } else {
                "its normal respawn".to_owned()
            },
        )
    });
    Some(format!(
        "Area {area} ({name}): {state}. Pocket ({}, {}) of {:.0} yards: creatures {} spawns, \
         {:.1} kills a minute ({:.2} a spawn), {:.2} players a spawn about, factor {:.1}, \
         a 5-minute respawn in {:.1} s; quest objects {} spawns, {:.1} uses a minute, factor {:.1}{}.{named}",
        key.0,
        key.1,
        h.pocket_yards,
        c.spawns,
        c.per_minute,
        c.per_minute / f64::from(c.spawns.max(1)),
        c.crowd,
        c.factor,
        five(&c),
        o.spawns,
        o.per_minute,
        o.factor,
        if h.objects { "" } else { " (off)" },
    ))
}

/// The map's pockets whose factor is 2 or more now, for `WVS_STATS_FILE`.
pub fn hot_pockets(map: &Map) -> usize {
    let Some(census) = map.hyperspawn.census.as_ref() else {
        return 0;
    };
    let h = &map.cfg.hyperspawn;
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let hot = |pockets: &AHashMap<PocketKey, Pocket>, counts: &AHashMap<PocketKey, u32>| {
        pockets
            .iter()
            .filter(|(k, p)| pocket_factor(map, **k, p.per_minute(now, window), counts, h) >= HOT)
            .count()
    };
    hot(&map.hyperspawn.creatures, &census.creatures)
        + hot(&map.hyperspawn.objects, &census.objects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_is_one_when_quiet_and_capped_at_its_most() {
        let cfg = HyperspawnConfig::default();
        assert_eq!(factor(0.0, &cfg), 1.0);
        assert_eq!(factor(f64::from(cfg.quiet_rate), &cfg), 1.0);
        assert!((factor(1.25, &cfg) - 77.0).abs() < 1e-3);
        assert_eq!(factor(100.0, &cfg), cfg.max_factor);
        let five = Duration::from_secs(300);
        assert_eq!(hastened(five, 1.0, &cfg), five);
        assert_eq!(hastened(five, 150.0, &cfg), Duration::from_secs(2));
        // Never longer than its own, under the floor as it is.
        assert_eq!(
            hastened(Duration::from_secs(1), 150.0, &cfg),
            Duration::from_secs(1)
        );
    }

    #[test]
    fn a_pocket_decays_over_its_window() {
        let now = crate::clock::now();
        let mut p = Pocket::default();
        for _ in 0..10 {
            p.add(now, 120.0);
        }
        assert!((p.per_minute(now, 120.0) - 5.0).abs() < 1e-9);
        let later = now + Duration::from_secs(120);
        assert!((p.score_at(later, 120.0) - 10.0 / std::f64::consts::E).abs() < 1e-9);
    }
}
