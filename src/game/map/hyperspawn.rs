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
//! outside the area it stands in is named in `named_also`. One a pool keeps
//! one of up (four places, the creature at one of them) is named too: each
//! of the pool's places is a home of its, and the pool picks where it comes
//! back. `named_ranks` lists the ranks taken besides the normal.
//!
//! Past the starting areas a run lists whole zones (`zones`): a spawn is
//! taken by its zone as by its area. A pocket's spawns are what stands
//! there at once: a pooled spawn counts the share of the time its pool
//! keeps it up ([`Upkeep`]).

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
use crate::game::map::pools::{Member, Upkeep};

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
    /// The zone and area of each spawn's place, once the navmesh has given
    /// them.
    places: AHashMap<(Kind, u32), (u32, u32)>,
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
    /// What stands at once in each pocket, of what the kill rate takes: a
    /// spawn counts one, a pooled one the share its pool keeps it up.
    creatures: AHashMap<PocketKey, f32>,
    objects: AHashMap<PocketKey, f32>,
    /// The named creatures, by template: those with one spawn on the map,
    /// or whose spawns are all one pool's that keeps one up. No quest
    /// giver's and no script's is among them; every rank is (`named_ranks`
    /// says which the rule takes).
    named: AHashMap<u32, Named>,
}

/// A named creature's template, as the census has it.
#[derive(Debug)]
struct Named {
    rank: u32,
    /// Where it may stand, by spawn: its one home, or each place of its
    /// pool.
    homes: Vec<(u32, Vector3d)>,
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
fn crowd(map: &Map, key: PocketKey, yards: f32, counts: &AHashMap<PocketKey, f32>) -> f64 {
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
    let mut spawns = 0.0f32;
    for dx in -1..=1 {
        for dy in -1..=1 {
            spawns += counts.get(&(key.0 + dx, key.1 + dy)).copied().unwrap_or(0.0);
        }
    }
    players as f64 / f64::from(spawns.max(1.0))
}

/// Pocket `key`'s factor: its kill rate's ([`factor`]), capped by its
/// crowd's ([`crowd_cap`]).
fn pocket_factor(
    map: &Map,
    key: PocketKey,
    per_minute: f64,
    counts: &AHashMap<PocketKey, f32>,
    h: &HyperspawnConfig,
) -> f32 {
    // A pool's share of a spawn is no less than one to its kills.
    let spawns = counts.get(&key).copied().unwrap_or(0.0).max(1.0);
    factor(per_minute / f64::from(spawns), h).min(crowd_cap(crowd(map, key, h.pocket_yards, counts), h))
}

/// Pocket `key`'s factor of `kind`, by the map's census (worked out
/// already: [`census`]), which it reads where it is.
fn factor_of(map: &Map, kind: Kind, key: PocketKey, per_minute: f64, h: &HyperspawnConfig) -> f32 {
    let Some(census) = map.hyperspawn.census.as_ref() else {
        return 1.0;
    };
    let counts = match kind {
        Kind::Creature => &census.creatures,
        Kind::Object => &census.objects,
    };
    pocket_factor(map, key, per_minute, counts, h)
}

pub fn hastened(base: Duration, factor: f32, cfg: &HyperspawnConfig) -> Duration {
    let floor = Duration::from_secs_f32(cfg.floor_secs.max(0.0));
    base.div_f32(factor.max(1.0)).max(floor).min(base)
}

/// A creature hyperspawn may speed up, by its template but for its rank:
/// no quest giver, no script's.
fn plain(t: &CreatureTemplate) -> bool {
    t.npc_flags & NPC_FLAG_QUESTGIVER == 0 && t.script_name.is_empty()
}

/// Whether the named rule takes a named creature of `rank`: a normal one
/// (not elite, rare or a boss), or one of a rank `named_ranks` lists.
fn rank_taken(rank: u32, h: &HyperspawnConfig) -> bool {
    rank == 0 || h.named_ranks.contains(&rank)
}

/// Whether a place (its zone and area) is one hyperspawn is on in: its
/// area listed, or its zone.
fn covers(h: &HyperspawnConfig, (zone, area): (u32, u32)) -> bool {
    h.areas.contains(&area) || h.zones.contains(&zone)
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
        let upkeep = Upkeep::of(map);
        let spawns = data
            .creature_spawns
            .get(&id)
            .map_or(&[][..], |v| v.as_slice());
        let mut rows: AHashMap<u32, Vec<&crate::game::data::CreatureSpawn>> = AHashMap::new();
        for s in spawns {
            for e in &s.entries {
                rows.entry(*e).or_default().push(s);
            }
        }
        let mut named: AHashMap<u32, Named> = AHashMap::new();
        for (e, rows) in &rows {
            let Some(t) = data.creature_template(*e).filter(|t| plain(t)) else {
                continue;
            };
            // One spawn; or each of its spawns a place of the one pool,
            // which keeps one of them up.
            let pool = upkeep.one_up(Member::Creature(rows[0].guid));
            let one = rows.len() == 1
                || (pool.is_some()
                    && rows
                        .iter()
                        .all(|s| upkeep.one_up(Member::Creature(s.guid)) == pool));
            if one {
                let homes = rows
                    .iter()
                    .map(|s| {
                        let home = Vector3d {
                            x: s.x,
                            y: s.y,
                            z: s.z,
                        };
                        (s.guid, home)
                    })
                    .collect();
                named.insert(*e, Named { rank: t.rank, homes });
            }
        }
        let mut creatures: AHashMap<PocketKey, f32> = AHashMap::new();
        for s in spawns {
            let Some(e) = s.entries.first().copied() else {
                continue;
            };
            let counts = !named.contains_key(&e)
                && data
                    .creature_template(e)
                    .is_some_and(|t| t.rank == 0 && plain(t));
            let share = upkeep.share(&data.scripts, Member::Creature(s.guid)) as f32;
            if counts && share > 0.0 {
                *creatures.entry(pocket_of(s.x, s.y, yards)).or_default() += share;
            }
        }
        let mut objects: AHashMap<PocketKey, f32> = AHashMap::new();
        for s in data.gameobject_spawns.get(&id).into_iter().flatten() {
            let counts = !s.despawned
                && data
                    .gameobject_templates
                    .get(&s.entry)
                    .is_some_and(|t| quest_object(&data, t));
            let share = upkeep.share(&data.scripts, Member::Object(s.guid)) as f32;
            if counts && share > 0.0 {
                *objects.entry(pocket_of(s.x, s.y, yards)).or_default() += share;
            }
        }
        map.hyperspawn.census = Some(Census {
            yards,
            creatures,
            objects,
            named,
        });
    }
    map.hyperspawn.census.as_ref().expect("just worked out")
}

/// The map's pools pick from other spawns than they did (an event came or
/// went): what they keep up is counted anew at the next death.
pub fn pools_changed(map: &mut Map) {
    map.hyperspawn.census = None;
}

/// The zone and area of a spawn's place: the navmesh's (kept once given),
/// else what the map knows of the object's.
fn place_of(
    map: &mut Map,
    kind: Kind,
    spawn: u32,
    at: Vector3d,
    known: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if let Some(p) = map.hyperspawn.places.get(&(kind, spawn)) {
        return Some(*p);
    }
    if let Some(p) = crate::game::map::world::zone_and_area(map, at) {
        map.hyperspawn.places.insert((kind, spawn), p);
        return Some(p);
    }
    known
}

/// Whether hyperspawn is on in this map at all.
fn on(map: &Map) -> bool {
    let cfg = &map.cfg.hyperspawn;
    cfg.enabled && !(cfg.areas.is_empty() && cfg.zones.is_empty()) && map.key.instance == 0
}

/// A creature died, its respawn `base` from now and its corpse to lie
/// `corpse`: both as hyperspawn has them. Its kill counts in its pocket if
/// it is one hyperspawn speeds up, in one of its areas or zones.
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
    // No quest giver's and no script's; of a rank either rule may take.
    let rank = map
        .realm
        .data
        .creature_template(entry)
        .filter(|t| plain(t))
        .map(|t| t.rank);
    let Some(rank) = rank.filter(|r| rank_taken(*r, h)) else {
        return (base, corpse);
    };
    let inside = place_of(map, Kind::Creature, spawn, home, known).is_some_and(|p| covers(h, p));
    // Outside the areas, only a named creature listed as standing in one
    // (`named_also`: where the navmesh gives its place another's id).
    if !inside && !h.named_also.contains(&entry) {
        return (base, corpse);
    }
    let key = pocket_of(home.x, home.y, h.pocket_yards);
    if census(map, h.pocket_yards).named.contains_key(&entry) {
        return named_died(map, g, entry, home, base, corpse, h);
    }
    // The kill rate is a normal creature's alone, whatever ranks the
    // named rule takes.
    if !inside || rank != 0 {
        return (base, corpse);
    }
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let pocket = map.hyperspawn.creatures.entry(key).or_default();
    pocket.add(now, window);
    let per_minute = pocket.per_minute(now, window);
    let f = factor_of(map, Kind::Creature, key, per_minute, h);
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
///
/// One a pool keeps one of up has each of the pool's places for a home
/// (`entry`'s, in the census): a player by any of them waits on it, once.
/// Where it comes back is its pool's pick, so those at the place it died
/// are no more its crowd than those at the next.
fn about(map: &Map, entry: u32, home: Vector3d, yards: f32) -> usize {
    use crate::game::map::combat::dist;
    let places = map
        .hyperspawn
        .census
        .as_ref()
        .and_then(|c| c.named.get(&entry))
        .map_or(&[][..], |n| n.homes.as_slice());
    map.players
        .values()
        .filter(|p| p.death == Death::Alive)
        .filter(|p| {
            let at = p.position();
            dist(at, home) <= yards
                || (places.len() > 1 && places.iter().any(|(_, h)| dist(at, *h) <= yards))
        })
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
    entry: u32,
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
    if about(map, entry, home, h.named_yards) < h.named_crowd as usize {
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
        if about(map, c.entry, c.home, h.named_yards) < h.named_crowd as usize {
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
/// `base`: as hyperspawn has it, a quest object in one of its areas or
/// zones counting in its pocket.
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
    if !place_of(map, Kind::Object, spawn, spot.at, spot.zone_area).is_some_and(|p| covers(h, p)) {
        return base;
    }
    let key = pocket_of(spot.at.x, spot.at.y, h.pocket_yards);
    census(map, h.pocket_yards);
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let pocket = map.hyperspawn.objects.entry(key).or_default();
    pocket.add(now, window);
    let per_minute = pocket.per_minute(now, window);
    let f = factor_of(map, Kind::Object, key, per_minute, h);
    hastened(base, f, h)
}

/// A pocket's numbers where someone stands, for `.hyperspawn`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// What stands in the pocket at once: a pooled spawn counts the share
    /// its pool keeps it up.
    pub spawns: f32,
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
    census(map, h.pocket_yards);
    let map: &Map = map;
    let (now, window) = (map.now, h.window_secs.max(1) as f64);
    let read = |p: Option<&Pocket>, counts: Option<&AHashMap<PocketKey, f32>>| {
        let per_minute = p.map_or(0.0, |p| p.per_minute(now, window));
        counts.map_or(
            Reading {
                spawns: 0.0,
                per_minute,
                crowd: 0.0,
                factor: 1.0,
            },
            |counts| Reading {
                spawns: counts.get(&key).copied().unwrap_or(0.0),
                per_minute,
                crowd: crowd(map, key, h.pocket_yards, counts),
                factor: pocket_factor(map, key, per_minute, counts, h),
            },
        )
    };
    let census = map.hyperspawn.census.as_ref();
    (
        key,
        read(map.hyperspawn.creatures.get(&key), census.map(|c| &c.creatures)),
        read(map.hyperspawn.objects.get(&key), census.map(|c| &c.objects)),
    )
}

/// The named rule's numbers at a named creature's home, for `.hyperspawn`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NamedReading {
    pub entry: u32,
    /// Yards from where the reading was asked to its home: the nearest of
    /// its pool's places, for one a pool keeps one of up.
    pub off: f32,
    /// The places it may stand at: one, or its pool's.
    pub places: usize,
    /// Living players within `named_yards` of its home, or of any of its
    /// places ([`about`]).
    pub about: usize,
    /// Whether its death now would be hastened: a crowd about it, in one
    /// of hyperspawn's areas or zones, the rule on.
    pub hastens: bool,
}

/// The named creature whose home is nearest `at`, as the named rule has it
/// now: of those it takes (a normal one, or of a rank listed).
pub fn named_reading(map: &mut Map, at: Vector3d) -> Option<NamedReading> {
    use crate::game::map::combat::dist;
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    let (entry, places, spawn, home) = census(map, h.pocket_yards)
        .named
        .iter()
        .filter(|(_, n)| rank_taken(n.rank, h))
        .flat_map(|(e, n)| n.homes.iter().map(move |(s, home)| (*e, n.homes.len(), *s, *home)))
        .min_by(|a, b| dist(a.3, at).total_cmp(&dist(b.3, at)))?;
    let known = crate::game::map::scripts::creature_of_spawn(map, spawn)
        .and_then(|g| map.creature(g))
        .and_then(|c| c.zone_area);
    let inside = h.named_also.contains(&entry)
        || place_of(map, Kind::Creature, spawn, home, known).is_some_and(|p| covers(h, p));
    let about = about(map, entry, home, h.named_yards);
    Some(NamedReading {
        entry,
        off: dist(home, at),
        places,
        about,
        hastens: on(map) && inside && h.named_crowd > 0 && about >= h.named_crowd as usize,
    })
}

/// A pocket's spawns as `.hyperspawn` shows them: whole, or to the
/// hundredth where a pool keeps a share of them up.
fn shown(spawns: f32) -> String {
    let s = format!("{spawns:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// `.hyperspawn`: the pocket where `g` stands.
pub fn report(map: &mut Map, g: Guid) -> Option<String> {
    let at = map.players.get(&g)?.position();
    let cfg = map.cfg.clone();
    let h = &cfg.hyperspawn;
    let (zone, area) = crate::game::map::world::zone_and_area(map, at)
        .or_else(|| map.players.get(&g).map(|p| (p.zone, p.area)))
        .unwrap_or((0, 0));
    let name = map
        .realm
        .data
        .area(area)
        .map_or_else(|| "unknown".to_owned(), |a| a.name.clone());
    let state = if !h.enabled {
        "hyperspawn is off"
    } else if map.key.instance != 0 || !covers(h, (zone, area)) {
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
        let (home, of) = if n.places > 1 {
            (
                format!("the nearest of its pool's {} places", n.places),
                "them",
            )
        } else {
            ("its home".to_owned(), "it")
        };
        format!(
            " Nearest named: {who} ({}), {home} {:.0} yards off, {} living players within \
             {:.0} yards of {of} ({} hasten it): {}.",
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
        shown(c.spawns),
        c.per_minute,
        c.per_minute / f64::from(c.spawns.max(1.0)),
        c.crowd,
        c.factor,
        five(&c),
        shown(o.spawns),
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
    let hot = |pockets: &AHashMap<PocketKey, Pocket>, counts: &AHashMap<PocketKey, f32>| {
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
