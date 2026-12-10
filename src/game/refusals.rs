//! What the server refuses a player without a word, a JSON line each, to
//! the file `[record] refusals` names (none without it): a hello, a quest
//! taken or turned in, a vendor's or a trainer's list asked of an NPC the
//! player may not deal with now, a quest object used out of reach. The
//! client is told nothing (mangos tells it nothing either), so a load
//! test's bot a yard too far off, or under the floor its NPC stands on,
//! sees only silence; this says which it was, and by how much.
//!
//! A line: `{"t":12.3,"player":"Name","what":"hello","entry":3139,"spawn":7,
//! "why":"out_of_reach","yards":7.1,"reach":5.8}`. `t` is the world's
//! seconds since the record began (the log's `refusals: a line each to`
//! line is written then, as the stats' is); `what` is what was asked
//! (`hello`, `gossip`, `accept`, `turn_in`, `vendor`, `trainer`, `use`),
//! of the creature or object `entry` (its GUID's counter, `spawn`); `why`
//! is one of [`Why`]'s names; `yards` and `reach`, where it was the
//! distance, how far off the player stood and how near they had to be.
//! Off, it costs a relaxed load where a request is dropped.

use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use wow_world_messages::Guid;

use crate::game::guid;
use crate::game::map::Map;

/// Why an NPC won't deal with a player now (`npc::npc_check`), or an
/// object can't be used by them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// No such creature (or player) on the map.
    NotThere,
    NpcDead,
    /// The NPC hasn't the service asked of it.
    NotItsService,
    PlayerDead,
    /// In flight, or out of their own control (stunned, feared, charmed).
    PlayerHeld,
    Hostile,
    Unfriendly,
    NpcFighting,
    NpcCharmed,
    NotSelectable,
    /// A stable master, and no hunter.
    NotAHunter,
    OutOfReach,
}

impl Why {
    pub fn name(self) -> &'static str {
        match self {
            Why::NotThere => "not_there",
            Why::NpcDead => "npc_dead",
            Why::NotItsService => "not_its_service",
            Why::PlayerDead => "player_dead",
            Why::PlayerHeld => "player_held",
            Why::Hostile => "hostile",
            Why::Unfriendly => "unfriendly",
            Why::NpcFighting => "npc_fighting",
            Why::NpcCharmed => "npc_charmed",
            Why::NotSelectable => "not_selectable",
            Why::NotAHunter => "not_a_hunter",
            Why::OutOfReach => "out_of_reach",
        }
    }
}

/// Where the lines go: the file's writer, or (a test's) a list.
enum Sink {
    File(std::sync::mpsc::Sender<String>),
    #[cfg(test)]
    Kept(std::sync::Arc<Mutex<Vec<String>>>),
}

static ON: AtomicBool = AtomicBool::new(false);
static SINK: Mutex<Option<Sink>> = Mutex::new(None);
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// Whether refusals are recorded.
#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Start writing to `path`, if it names a file. The writing is on a
/// thread of its own.
pub fn start(path: &Path) {
    if path.as_os_str().is_empty() {
        return;
    }
    let file = match std::fs::File::create(path) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("[record] refusals: can't create {}: {e}", path.display());
            return;
        }
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let spawned = std::thread::Builder::new().name("refusals".into()).spawn(move || {
        let mut out = std::io::BufWriter::new(file);
        while let Ok(line) = rx.recv() {
            let mut wrote = writeln!(out, "{line}");
            for more in rx.try_iter() {
                wrote = wrote.and_then(|()| writeln!(out, "{more}"));
            }
            if let Err(e) = wrote.and_then(|()| out.flush()) {
                tracing::warn!("refusals: can't write: {e}; stopping");
                ON.store(false, Ordering::Relaxed);
                return;
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("refusals: no thread to write on: {e}");
        return;
    }
    let _ = BEGAN.set(crate::clock::now());
    *SINK.lock() = Some(Sink::File(tx));
    tracing::info!("refusals: a line each to {}", path.display());
    ON.store(true, Ordering::Relaxed);
}

/// Keep the lines in a list instead of a file, and hand the list back:
/// for a test.
#[cfg(test)]
pub fn keep() -> std::sync::Arc<Mutex<Vec<String>>> {
    let kept = std::sync::Arc::new(Mutex::new(Vec::new()));
    let _ = BEGAN.set(crate::clock::now());
    *SINK.lock() = Some(Sink::Kept(kept.clone()));
    ON.store(true, Ordering::Relaxed);
    kept
}

fn write(map: &Map, player: Guid, what: &str, of: Guid, why: Why, reach: Option<(f32, f32)>) {
    let Some(p) = map.players.get(&player) else {
        return;
    };
    let t = BEGAN.get().map_or(0.0, |b| crate::clock::since(*b).as_secs_f64());
    let mut line = serde_json::json!({
        "t": (t * 10.0).round() / 10.0,
        "player": &*p.name,
        "what": what,
        "entry": guid::entry(of),
        "spawn": guid::counter(of),
        "why": why.name(),
    });
    if let (Why::OutOfReach, Some((yards, reach))) = (why, reach) {
        line["yards"] = serde_json::json!((f64::from(yards) * 10.0).round() / 10.0);
        line["reach"] = serde_json::json!((f64::from(reach) * 10.0).round() / 10.0);
    }
    match &*SINK.lock() {
        Some(Sink::File(tx)) => {
            let _ = tx.send(line.to_string());
        }
        #[cfg(test)]
        Some(Sink::Kept(kept)) => kept.lock().push(line.to_string()),
        None => {}
    }
}

/// `player` asked `what` of the creature `npc` (for its service `flag`)
/// and is given no answer: written, with why the NPC won't deal with them
/// now. Nothing, if it would.
pub fn npc(map: &Map, player: Guid, npc: Guid, flag: u32, what: &str) {
    if !on() || !guid::is_unit(npc) {
        return;
    }
    if let Err(why) = crate::game::map::npc::npc_check(map, player, npc, flag) {
        write(map, player, what, npc, why, crate::game::map::npc::reach(map, player, npc));
    }
}

/// `player` asked `what` of the object `object` and is given no answer:
/// written, if it is that they are dead or out of its reach.
pub fn object(map: &Map, player: Guid, object: Guid, what: &str) {
    if !on() {
        return;
    }
    let Some(p) = map.players.get(&player) else {
        return;
    };
    if p.death != crate::game::map::death::Death::Alive {
        write(map, player, what, object, Why::PlayerDead, None);
    } else if !crate::game::map::objects::within_reach(map, player, object) {
        let yards = map
            .gameobject(object)
            .map(|o| crate::game::map::combat::dist(p.position(), o.position));
        let reach = yards.map(|y| (y, crate::game::map::objects::INTERACT_YARDS));
        write(map, player, what, object, Why::OutOfReach, reach);
    }
}

/// `player` asked `what` of `giver`, a creature or an object, over a
/// quest, and is given no answer.
pub fn giver(map: &Map, player: Guid, giver: Guid, what: &str) {
    if !on() {
        return;
    }
    if guid::is_game_object(giver) {
        object(map, player, giver, what);
    } else {
        npc(map, player, giver, crate::game::map::npc::NPC_FLAG_QUESTGIVER, what);
    }
}
