//! Maps: each map, or instance of one, is an actor that owns everything in
//! it, handles its players' packets as they arrive, and runs a 20 Hz update
//! for what time drives.

pub mod account_data;
pub mod acks;
pub mod ai;
pub mod arena;
pub mod assistance;
pub mod auction;
pub mod aura_index;
pub mod auras;
pub mod bank;
pub mod batch;
pub mod battleground;
#[cfg(all(feature = "world-bench", target_os = "linux"))]
pub mod bench_probe;
// The probe reads its thread's CPU time and context switches as Linux has
// them (`RUSAGE_THREAD`), and the benchmarks that read it read `/proc`:
// elsewhere the feature is one error here, not each of theirs.
#[cfg(all(feature = "world-bench", not(target_os = "linux")))]
compile_error!(
    "the `world-bench` feature (wvs-world-bench, the crowd and battle benches) needs Linux: \
     its probe reads per-thread CPU time and context switches (RUSAGE_THREAD)"
);
pub mod bones;
pub mod boss_mechanics;
pub mod bwl;
pub mod captured;
pub mod charge;
pub mod chat;
pub mod cinematic;
pub mod class_quests;
pub mod combat;
pub mod conditions;
pub mod corpses;
pub mod creature;
pub mod creature_combat;
pub mod creature_groups;
pub mod creature_motion;

pub mod death;
pub mod derive;
pub mod duel;
pub mod elites;
pub mod enchant;
pub mod environment;
pub mod escorts;
pub mod event_ai;
pub mod event_quests;
pub mod eviction;
pub mod exploration;
pub mod extra_effects;
pub mod gameobject;
pub mod gm;
pub mod gm_dev;
pub mod grid;
pub mod guards;
pub mod handlers;
pub mod hyperspawn;
pub(crate) mod instance_adapters;
pub mod instance_script;
pub mod intoxication;
pub mod inventory;
pub mod item_rules;
pub mod item_scripts;
pub mod items;
pub mod items_misc;
pub mod local_defense;
pub mod login;
pub mod loot;
pub mod map_events;
pub mod meeting_stones;
pub mod misc;
pub mod mounts;
pub mod move_guard;
pub mod movement;
pub mod moves;
pub mod nav;
pub mod necrotic_camps;
pub mod npc;
pub mod objects;
pub mod observers;
pub mod obstacles;
pub mod outdoor_pvp;
pub mod pets;
pub mod player;
pub mod player_motion;
pub mod pools;
pub mod proc_scripts;
pub mod procs;
pub mod professions;
pub mod pvp;
pub mod query;
pub mod quests;
pub mod questshare;
pub mod ranged;
pub mod ready;
pub mod record;
pub mod reputation;
pub mod rest;
pub mod scripts;
pub mod set_procs;
pub mod skills;
pub mod social;
pub mod spawn_auras;
pub mod spell_areas;
pub mod spells;
pub mod stats;
pub mod supervise;
pub mod tap;
pub mod terrain;
pub mod tickets;
pub mod tiles;
pub mod trade;
pub mod trade_spells;
pub mod trinkets;
pub mod ubrs_stadium;
pub mod values;
pub mod vendor;
pub mod views;
#[doc(hidden)]
pub mod vis_bench;
pub mod visibility;
pub mod world;
pub mod world_states;

use std::sync::Arc;
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::RwLock;
use slab::Slab;
use tokio::sync::{mpsc, oneshot};
use tracing::{debug, info, warn};
use wow_world_messages::Guid;
use wow_world_messages::vanilla::opcodes::ClientOpcodeMessage;

use crate::game::Realm;
use crate::game::fields::Visibility;
use crate::game::guid;
use crate::game::map::creature::Creature;
use crate::game::map::gameobject::GameObject;
use crate::game::map::grid::Grid;
use crate::game::map::player::Player;
use crate::game::registry::Online;
use crate::game::store::CharacterRow;
use crate::game::update::{self, Batch};

/// A map, and which copy of it: 0 for the open world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MapKey {
    pub map: u32,
    pub instance: u32,
}

impl MapKey {
    pub const fn world(map: u32) -> Self {
        Self { map, instance: 0 }
    }
}

impl std::fmt::Display for MapKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.instance == 0 {
            write!(f, "map {}", self.map)
        } else {
            write!(f, "map {} instance {}", self.map, self.instance)
        }
    }
}

/// What a map is sent.
#[allow(clippy::large_enum_variant)] // Packets move through the channel once.
pub enum MapEvent {
    Arrive(Box<Arrival>),
    /// A player's client's packet, by the session it came from: one from
    /// a session whose player another login has taken over since is
    /// dropped, as a [`MapEvent::Disconnect`] is. It holds its room in the
    /// session's share of the mailbox until it is handled.
    Packet(
        Guid,
        ClientOpcodeMessage,
        tokio::sync::mpsc::UnboundedSender<crate::game::session::Control>,
        Room,
    ),
    /// A client's `MSG_MOVE_HEARTBEAT`, the newest it has sent: one it
    /// sends while this waits, with nothing sent after this, takes its
    /// place in the slot ([`Heartbeat`]). As a [`MapEvent::Packet`]
    /// otherwise.
    Heartbeat(
        Guid,
        Arc<Heartbeat>,
        tokio::sync::mpsc::UnboundedSender<crate::game::session::Control>,
        Room,
    ),
    /// A player's client has gone, by the session it went from: one whose
    /// player another login has taken over since leaves them be.
    Disconnect(
        Guid,
        tokio::sync::mpsc::UnboundedSender<crate::game::session::Control>,
    ),
    /// Run code on the map: how a service changes something a map owns.
    Call(Box<dyn FnOnce(&mut Map) + Send>),
    /// Save everyone and stop.
    Shutdown(oneshot::Sender<()>),
    /// Stop: an empty copy that goes.
    Stop,
}

/// Room in a session's share of its map's mailbox (`[network]
/// max_queued_packets`): what a client's packet sends holds it until the
/// map has handled it, and the session reads no more of the client while
/// its share is full. `None` for what no session sent.
pub type Room = Option<tokio::sync::OwnedSemaphorePermit>;

/// A mover's heartbeat waiting for its map: the session puts its client's
/// newest in the slot while the map hasn't taken it, so a map that has
/// fallen behind takes the mover's last heartbeat, not each of them. Only
/// while nothing else the client sent waits behind it, and only one that
/// says the same of the mover's state (its flags): every other packet
/// keeps its place, and a heartbeat never goes ahead of one
/// (`Session::heartbeat`).
#[derive(Debug, Default)]
pub struct Heartbeat(parking_lot::Mutex<Option<wow_world_messages::vanilla::MovementInfo>>);

impl Heartbeat {
    pub fn new(info: wow_world_messages::vanilla::MovementInfo) -> Self {
        Self(parking_lot::Mutex::new(Some(info)))
    }

    /// `info` in the place of the heartbeat waiting in the slot, if one is
    /// and it says the same of the mover's state (its movement flags: a
    /// run, a fall, a swim, a jump, a deck): one that differs, a fall's
    /// last or a swim's first, is the map's to see, and stays. `None` if
    /// the slot is empty (the map took the last); else whether it took
    /// the place.
    pub fn coalesce(&self, info: wow_world_messages::vanilla::MovementInfo) -> Option<bool> {
        let mut slot = self.0.lock();
        let waiting = slot.as_mut()?;
        if waiting.flags != info.flags {
            return Some(false);
        }
        *waiting = info;
        Some(true)
    }

    /// `info` in the slot, which the map has emptied: the session's, the
    /// only one that fills it.
    pub fn fill(&self, info: wow_world_messages::vanilla::MovementInfo) {
        *self.0.lock() = Some(info);
    }

    /// Whether a heartbeat is waiting in the slot.
    pub fn waiting(&self) -> bool {
        self.0.lock().is_some()
    }

    /// The map takes the waiting heartbeat.
    pub fn take(&self) -> Option<wow_world_messages::vanilla::MovementInfo> {
        self.0.lock().take()
    }
}

/// A player coming into a map.
pub struct Arrival {
    pub kind: ArrivalKind,
    pub online: Arc<Online>,
}

pub enum ArrivalKind {
    /// Logging in, from a stored character.
    Login(Box<CharacterRow>),
    /// From another map.
    Transfer(Box<Player>),
}

/// A handle to a map's actor.
#[derive(Clone)]
pub struct MapHandle {
    pub key: MapKey,
    tx: mpsc::UnboundedSender<MapEvent>,
}

impl std::fmt::Debug for MapHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MapHandle({})", self.key)
    }
}

impl MapHandle {
    /// A handle to no map, closed: for one online before their map is
    /// chosen, which takes nothing sent meanwhile (as a map gone).
    pub fn detached(key: MapKey) -> Self {
        let (tx, _) = mpsc::unbounded_channel();
        Self { key, tx }
    }

    pub fn send(&self, event: MapEvent) -> bool {
        self.try_send(event).is_ok()
    }

    /// An event sent, or given back if the actor has gone. What this thread
    /// has corked goes first: the map it goes to may send to the same
    /// clients.
    #[allow(clippy::result_large_err)] // Handing the event back unmoved.
    pub fn try_send(&self, event: MapEvent) -> Result<(), MapEvent> {
        crate::game::conn::uncork();
        self.tx.send(event).map_err(|mpsc::error::SendError(e)| e)
    }

    /// An arrival sent, or given back if the actor has gone.
    fn try_arrive(&self, arrival: Box<Arrival>) -> Result<(), Box<Arrival>> {
        match self.try_send(MapEvent::Arrive(arrival)) {
            Err(MapEvent::Arrive(a)) => Err(a),
            _ => Ok(()),
        }
    }

    /// Whether the actor has gone: what is sent is lost.
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Whether both are handles to the same actor: a copy started again
    /// has the key of the one that stopped, and a queue of its own.
    pub fn same(&self, other: &MapHandle) -> bool {
        self.tx.same_channel(&other.tx)
    }

    pub fn call(&self, f: impl FnOnce(&mut Map) + Send + 'static) -> bool {
        self.send(MapEvent::Call(Box::new(f)))
    }

    /// Run `f` on the map and wait for what it returns.
    pub async fn query<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Map) -> T + Send + 'static,
    ) -> Option<T> {
        let (tx, rx) = oneshot::channel();
        self.call(move |m| {
            let _ = tx.send(f(m));
        });
        rx.await.ok()
    }
}

/// Every map that is running.
#[derive(Default)]
pub struct Maps {
    handles: RwLock<AHashMap<MapKey, MapHandle>>,
    /// The server is shutting down: every map has saved its players.
    closed: std::sync::atomic::AtomicBool,
}

impl Maps {
    /// The map's handle, starting its actor if it isn't running, or has
    /// gone (a supervisor's restart of a child that died).
    pub fn get(&self, realm: &Arc<Realm>, key: MapKey) -> MapHandle {
        if let Some(h) = self.handles.read().get(&key)
            && !h.is_closed()
        {
            return h.clone();
        }
        let mut handles = self.handles.write();
        if let Some(h) = handles.get(&key) {
            if !h.is_closed() {
                return h.clone();
            }
            if !self.is_closed() {
                tracing::error!("{key}'s actor has gone; starting it again");
            }
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let handle = MapHandle { key, tx };
        // Read under the lock `Maps::close` takes: a map started before
        // the shutdown hears of it, and one asked for after is never
        // started, but saves whoever comes to it (`let_go`).
        if self.is_closed() {
            tokio::spawn(let_go_all(realm.clone(), key, rx));
        } else {
            let map = Map::new(key, realm.clone(), handle.clone());
            tokio::spawn(run(map, rx));
            info!("started {key}");
        }
        handles.insert(key, handle.clone());
        handle
    }

    /// Stop a copy and forget it: the next visit starts a fresh one.
    pub fn stop(&self, key: MapKey) {
        if let Some(h) = self.handles.write().remove(&key) {
            h.send(MapEvent::Stop);
            info!("stopped {key}");
        }
    }

    pub fn all(&self) -> Vec<MapHandle> {
        self.handles.read().values().cloned().collect()
    }

    /// The server is shutting down: every map started, to be told to save
    /// everyone. None starts after ([`Maps::get`]).
    pub fn close(&self) -> Vec<MapHandle> {
        let handles = self.handles.write();
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
        handles.values().cloned().collect()
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// How often each map logs its numbers.
pub const REPORT_EVERY: Duration = Duration::from_secs(60);

/// The map update's period.
pub const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// The most a burst of events runs before the map looks at its ticker
/// again (`run`): an update is due every [`UPDATE_INTERVAL`].
pub const EVENT_BURST: Duration = Duration::from_millis(20);

/// Whether the map's loop takes an update that is due before the events
/// waiting (`run`): it does, but for once after each update, when the
/// mailbox has something (`events_turn`). An update due goes first so that
/// a burst's cap is worth something; but a map whose updates each take
/// longer than their interval always has one due, and going first every
/// time it never read its mailbox: at a speed of 50 (an interval of one
/// real millisecond) a continent's update of 1.5 ms left 19,000 packets
/// waiting, its players' casts answered seconds late or not at all. So a
/// client's packet waits one update at most, and a late map gives a burst
/// (up to [`EVENT_BURST`]) of its time between updates to its mailbox.
fn update_first(events_turn: bool, mailbox: usize) -> bool {
    !(events_turn && mailbox > 0)
}
/// How long a client has to acknowledge a teleport before its movement is
/// heeded again.
const TELEPORT_TIMEOUT: Duration = Duration::from_secs(5);
/// A teleport within the map shorter than this, in yards, keeps the
/// player's fight ([`Map::near_teleport`], mangos's `NearTeleportTo`).
pub const NEAR_TELEPORT_KEEPS_COMBAT: f32 = 100.0;
/// The mark in the counter of a creature or object the map makes itself,
/// above the data's spawns' (`Map::creature_counter`).
pub const OWN_MARK: u32 = 0x80_0000;
/// A pet's, guardian's or totem's mark.
pub const PET_MARK: u32 = 0xA0_0000;

/// The first of `g`'s beats of period `every` after `now`, counted from
/// `start` (the map's). Each object keeps to a phase of its own in the
/// period, from its guid, so timers set going in the same update don't
/// stay in step: were each next time `now + every`, an update would take
/// every timer that came due since the last, and the timers would gather
/// on the slow updates, a beat that costs every tenth update twice the
/// others. On its phase a timer's period is `every` still; only the first
/// wait after it starts is shorter, by up to `every`.
pub fn next_beat(start: Instant, g: Guid, every: Duration, now: Instant) -> Instant {
    let period = every.as_millis().max(1) as u64;
    // A guid's phase: Fibonacci hashing, so consecutive counters spread.
    let phase = (g.guid().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) % period;
    let anchor = start + Duration::from_millis(phase);
    if now < anchor {
        return anchor;
    }
    let beats = (now - anchor).as_millis() as u64 / period + 1;
    anchor + Duration::from_millis(beats * period)
}

/// What Tracy shows of a map (docs/PROFILING.md): its updates, a frame
/// each, and four plots, once a second.
struct MapProfile {
    frame: crate::tracy::FrameName,
    players: crate::tracy::Plot,
    awake: crate::tracy::Plot,
    mailbox: crate::tracy::Plot,
    outbound: crate::tracy::Plot,
    plot_at: Instant,
}

impl MapProfile {
    /// `None` while Tracy is off. A map by its name, a copy by its name and
    /// instance id.
    fn new(key: MapKey, realm: &Realm) -> Option<Self> {
        use crate::tracy::{Format, FrameName, Plot};
        if !crate::tracy::on() {
            return None;
        }
        let name = realm
            .data
            .maps
            .get(&key.map)
            .map_or_else(|| format!("map {}", key.map), |m| m.name.clone());
        let name = if key.instance == 0 {
            name
        } else {
            format!("{name} #{}", key.instance)
        };
        Some(Self {
            frame: FrameName::new(&name),
            players: Plot::new(&format!("{name}: players"), Format::Number),
            awake: Plot::new(&format!("{name}: creatures awake"), Format::Number),
            mailbox: Plot::new(&format!("{name}: mailbox"), Format::Number),
            outbound: Plot::new(&format!("{name}: outbound queued"), Format::Bytes),
            plot_at: crate::clock::now(),
        })
    }
}

/// Per-map counters, for `.maps` and the logs.
#[derive(Debug, Default, Clone, Copy)]
pub struct MapStats {
    pub updates: u64,
    pub events: u64,
    pub last_update: Duration,
    pub max_update: Duration,
    /// Since the last report: updates, their total time, and the slowest.
    pub window_updates: u32,
    pub window_total: Duration,
    pub window_max: Duration,
    /// Events, update steps and creatures' turns that panicked and were
    /// let go.
    pub panics: u64,
    /// Creatures that kept panicking, despawned for good.
    pub quarantined: u32,
    /// Times the map was built again after its update kept panicking.
    pub restarts: u32,
    /// A burst's movement packets taken across the threads, and handled
    /// alone (`moves`).
    pub moves_across: u64,
    pub moves_alone: u64,
}

/// Holds being released: any left when it goes (a step that panicked) are
/// let go, so a client is never held for good.
struct Held(Vec<(Guid, crate::game::conn::Outbound)>);

impl Drop for Held {
    fn drop(&mut self) {
        for (_, out) in self.0.drain(..) {
            out.release(Vec::new());
        }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        drop(Held(std::mem::take(&mut self.holding)));
    }
}

pub struct Map {
    pub key: MapKey,
    pub realm: Arc<Realm>,
    /// The realm's settings, taken at the start of each update: a reload
    /// is seen whole, between updates, never mid-step.
    pub cfg: Arc<crate::game::RealmConfig>,
    /// The reload `cfg` is of ([`crate::game::Realm::config_generation`]).
    cfg_generation: u64,
    pub handle: MapHandle,
    pub players: AHashMap<Guid, Player>,
    /// The players' clients, numbered for the sets a broadcast goes to.
    pub clients: observers::ClientTable,
    pub creatures: Slab<Creature>,
    pub creature_by_guid: AHashMap<Guid, usize>,
    pub gameobjects: Slab<GameObject>,
    pub gameobject_by_guid: AHashMap<Guid, usize>,
    /// The game objects (their keys) that may have changed since the last
    /// update's flush: every change to one goes through
    /// `Map::gameobject_mut`, or comes with `Map::add_gameobject`.
    touched_objects: Vec<usize>,
    /// The creatures (their keys) that may have changed since the last
    /// update's flush, each once (`Creature::values_touched`): every change
    /// to one goes through `Map::creature_mut` or `Map::creature_at_mut`,
    /// or comes with `Map::add_creature`. What the flush looks at, where it
    /// looked at every creature on the map for its dirty flag: a continent
    /// asleep paid for its tens of thousands every update.
    pub(crate) values_touched: Vec<usize>,
    /// Players' corpses, and the bones they turn to (`bones`).
    pub corpses: AHashMap<Guid, death::Corpse>,
    /// The bones lying in `corpses`, and when each goes.
    pub bones: Vec<(Instant, Guid)>,
    /// Creatures dead and waiting to decay or respawn.
    pub dead_creatures: Vec<Guid>,
    /// Vendors' limited stock: (vendor, item).
    pub vendor_stock: AHashMap<(Guid, u32), vendor::Stock>,
    pub nav: Option<nav::Nav>,
    /// The map's terrain tiles: liquid kinds and areas.
    pub terrain: Option<terrain::Terrain>,
    /// A sweep for idle tiles is under way (`tiles::update`).
    pub tiles_unloading: bool,
    pub grid: Grid,
    /// Objects whose visibility must be worked out at the next update.
    pub visibility_dirty: visibility::Dirty,
    /// A group's roster changed for a player here since the last update:
    /// whose kill each tapped creature is is looked at again
    /// (`tap::roster_changed`).
    pub taps_stale: bool,
    /// Objects each observer must be told to forget at the next update.
    pub forget: AHashMap<Guid, Vec<Guid>>,
    /// Each observer's blocks for the coming update.
    pub batches: AHashMap<Guid, Batch>,
    /// Create blocks built this update (or this event, between updates), by
    /// object, for every observer that needs one; an object's is dropped
    /// when it is teleported ([`Map::uncache_create`]).
    create_cache: AHashMap<Guid, Arc<[u8]>>,
    /// The update's frames of `SMSG_UPDATE_OBJECT`, by their packets'
    /// content: one sent alike to many (a crowd told of a newcomer, the
    /// crowd's creates for newcomers) is framed and compressed once.
    shared_frames: update::SharedFrames,
    /// The update's values blocks told alike (`values`), and the packets
    /// they were put in, to be sent after the batches.
    pub(crate) shared_values: values::Shared,
    shared_packets: values::Packets,
    pub stats: MapStats,
    /// How long the map keeps its players' movement before it sends it on
    /// ([`batch`]): its own, steered by its load.
    pub batch: batch::BatchWindow,
    pub started: Instant,
    pub now: Instant,
    /// The next counters of the creatures and game objects the map makes
    /// itself (summons, pets, a script's objects): take them through
    /// [`Map::creature_counter`], [`Map::pet_counter`] and
    /// [`Map::object_counter`].
    pub next_creature_counter: u32,
    pub next_object_counter: u32,
    /// The counters of those on the map now, creatures' and objects' apart
    /// (`true` for an object), so none is given twice.
    own_counters: ahash::AHashSet<(bool, u32)>,
    pub next_spline_id: u32,
    /// When grouped players' stats next go out.
    pub member_stats_at: Instant,
    /// Where the last look at the member stats left off, and what their
    /// moments in the second are counted from (`social::push_member_stats`).
    pub member_stats_last: Instant,
    pub member_stats_epoch: Instant,
    /// Since when a copy has had no one in it.
    pub empty_since: Option<Instant>,
    /// The actor stops after this update.
    pub stopping: bool,
    /// The match, on a battleground's copy.
    pub battleground: Option<battleground::Match>,
    /// Alterac Valley's world copy (map 30 outside any match): its
    /// leaders' scripts' state ([`battleground::av_scripts::world_update`]).
    pub valley: Option<battleground::av_scripts::State>,
    /// Objects every player in the map knows: the boats and zeppelins.
    pub globals: Vec<Guid>,
    /// Rolls under way and gathered nodes to bring back.
    pub loot_state: loot::MapLoot,
    /// A continent's world PvP: the Plaguelands' towers, Silithus.
    pub outdoor: Option<outdoor_pvp::Outdoor>,
    /// The DB scripts running.
    pub scripts: scripts::Runner,
    /// The encounters' spell mechanics' own state.
    pub bosses: boss_mechanics::State,
    /// A copy's instance script and its data.
    pub instance: instance_script::State,
    /// Creatures whose spawned events run at the next update.
    pub ai_spawned: Vec<Guid>,
    /// The creatures' despawns waiting, by when they are due
    /// (`event_ai::update_despawns`).
    pub despawns: event_ai::Despawns,
    /// Creatures by the spawn they came from.
    pub by_spawn: AHashMap<u32, Guid>,
    /// Objects a script changed that go back: (when, object, state; MAX
    /// to go).
    pub object_resets: Vec<(Instant, Guid, u32)>,
    /// Groups scripts made: member → (leader, distance, angle, flags).
    pub script_groups: AHashMap<Guid, (Guid, f32, f32, u32)>,
    /// The spawns a script took out of their database group, for as long
    /// as the map is up: a member that left, every one of a group whose
    /// leader left (its leader's spawn too).
    pub left_groups: ahash::AHashSet<u32>,
    /// Formations whose leader died, by the leader's spawn: the member
    /// leading their patrol meanwhile.
    pub acting_leaders: AHashMap<u32, Guid>,
    /// Formations a script made whose leader died on its walk, by the
    /// leader: the member leading it on meanwhile.
    pub script_acting: AHashMap<Guid, Guid>,
    /// Linked slaves' spawns held back by their master's life, to come in
    /// once it allows (vmangos's `CanSpawn`, Thistle Tea's `:held`).
    pub held_slaves: ahash::AHashSet<u32>,
    /// The spawn pools here, by their root: what each has picked.
    pub pools: AHashMap<u32, pools::PoolState>,
    /// Scripted map events under way.
    pub map_events: map_events::Events,
    pub spells: spells::MapSpells,
    /// Creatures that may be awake: seen by a player, or in a fight
    /// (attacking, attacked, evading, or down in a feign death). Every
    /// creature that is, and some that were: a player coming to know one
    /// adds it, as does [`Map::note_fighting`], and the first of an
    /// update's looks lets go of those no longer awake. The update's looks
    /// for what only an awake creature could be go through it
    /// ([`Map::awake_where`]), not every creature.
    pub awake: Awake,
    /// What is kept of the creatures' auras for the looks at them: who
    /// has any, when each one's first is due, and who holds what the
    /// single-target auras, the area auras' refresh and the boss mechanics
    /// look for ([`aura_index`]). A creature's auras are only ever changed
    /// through `auras::auras_mut`, which notes its creature there, as
    /// `Map::add_creature` notes one that arrives.
    pub aura_index: aura_index::AuraIndex,
    /// Creatures that may be pets (controlled: a pet, a guardian, a totem,
    /// one charmed): every creature that is, and some that were. What
    /// makes a creature one adds it (`pets::charmed`), as
    /// `Map::add_creature` adds one that arrives as one;
    /// `Map::pets_where` lets go of those that aren't.
    pub pets: ahash::AHashSet<Guid>,
    /// Creatures that may be charging: every creature that is, and some
    /// that were. `charge::start` adds its creature, as `Map::add_creature`
    /// adds one that arrives charging; `Map::charging_where` lets go of
    /// those that aren't.
    pub charging: ahash::AHashSet<Guid>,
    /// Creatures that may be casting: every creature that is, and some
    /// that were. Every cast begins at `Map::caster_mut`, which adds its
    /// creature, as `Map::add_creature` adds one that arrives casting;
    /// `Map::casting_where` lets go of those not. The update's looks for a
    /// creature's cast go through it, where they went through every
    /// creature while any on the map cast (review 5's combat 6).
    pub casting: ahash::AHashSet<Guid>,
    /// Creatures that may be fleeing (`Engagement::flee`): every creature
    /// that is, and some that were. What sets one fleeing notes it first
    /// ([`Map::note_fleeing`]), as `Map::add_creature` notes one that
    /// arrives fleeing; `Map::fleeing_where` lets go of those not. The
    /// update's look for a flight that is over goes through it, where it
    /// went through every creature while any on the map fled.
    pub fleeing: ahash::AHashSet<Guid>,
    /// Creatures that may have a call for help on its way
    /// (`Engagement::assist`), as `fleeing`: `assistance::drawn_in` notes
    /// its caller, and `Map::calling_where` lets go of those with none.
    pub calling: ahash::AHashSet<Guid>,
    /// Creatures that may be short of health or mana: every creature that
    /// is, and some that were (`creature_combat::regenerate`,
    /// [`Map::short_where`]).
    pub short: creature_combat::Short,
    /// Escort and follower quests under way.
    pub escorts: Vec<escorts::Active>,
    /// The Elemental Invasion's rifts and their invaders.
    pub rifts: AHashMap<Guid, crate::game::elemental::Rift>,
    pub rifts_checked_at: Option<Instant>,
    /// Ghost Magnets calling their spectres.
    pub magnets: AHashMap<Guid, crate::game::ghost_magnet::Magnet>,
    /// Cheer speakers running their cities' fireworks shows.
    pub speakers: AHashMap<Guid, crate::game::cheer_speakers::Speaker>,
    /// The Scourge Invasion's camps, by their summoning circles.
    pub camps: AHashMap<Guid, necrotic_camps::Camp>,
    /// Gurubashi Arena's battles and Booty Run (on its continent).
    pub arena: arena::Arena,
    /// Objects spells summoned, traps, rituals and quest objects.
    pub objects: objects::Objects,
    /// Hyperspawn's pockets (`[hyperspawn]`).
    pub hyperspawn: hyperspawn::Hyperspawn,
    /// The clients held ([`Map::hold`]) until their creates go.
    pub holding: Vec<(Guid, crate::game::conn::Outbound)>,
    /// In the update's steps before its visibility: those held that have
    /// frames waiting are let go at each step's end ([`Map::let_go_waiting`]).
    pub(crate) let_go_after_steps: bool,
    /// What came into the map (or was placed in it) since the update's
    /// visibility, near players ([`Map::hold_near`]).
    pub fresh: Vec<Guid>,
    /// Creatures whose victim's client forgot them in this visibility
    /// step, with that victim: their fights are seen to once it is done
    /// ([`creature_combat::out_of_sight`]).
    pub lost_sight: Vec<(Guid, Guid)>,
    /// Scripted area triggers resting from their cooldown, until when.
    pub trigger_cooldowns: AHashMap<u32, Instant>,
    /// The leash clocks creatures in one fight share.
    pub leashes: creature_combat::Leashes,
    /// The towns' alarms, and Jaina's comings and goings here.
    pub guards: guards::Guards,
    /// Who has panicked lately, and when the map has had enough.
    pub health: supervise::Health,
    /// The fight record, while it is on (`record`, `[record]`).
    pub record: Option<Box<record::Recorder>>,
    /// What Tracy shows of the map, while Tracy is on.
    profile: Option<MapProfile>,
    /// Panics a test arms.
    #[cfg(test)]
    pub faults: crate::game::supervisor::Faults,
}

/// The creatures that may be awake (`Map::awake`), and their keys in key
/// order for the update's looks. The set is pruned once an update, at its
/// first look, into `keys`; what is added after (a creature drawn into a
/// fight by another's turn, one summoned) goes into `added`, and is merged
/// into `keys` at the next look. So every look finds every creature awake
/// as it looks, as a look through every creature would, without each
/// re-checking and sorting tens of thousands of members.
#[derive(Debug, Default)]
pub struct Awake {
    set: ahash::AHashSet<Guid>,
    /// The members' keys, sorted and without repeats: with `added`'s,
    /// every member's. Some may be stale (a creature gone, its key taken
    /// by another); a look takes only creatures awake, and keys of a slab.
    keys: Vec<usize>,
    /// Members added since `keys` was made, or added again under a new key.
    added: Vec<Guid>,
    /// The update (`MapStats::updates`) the set was last pruned in.
    pruned: Option<u64>,
}

impl Awake {
    /// `g` may be awake from now.
    pub fn insert(&mut self, g: Guid) {
        if self.set.insert(g) {
            self.added.push(g);
        }
    }

    /// `g` arrives in the map, awake, under a key of its own (perhaps a
    /// member before, under another).
    fn arrive(&mut self, g: Guid) {
        self.set.insert(g);
        self.added.push(g);
    }

    pub fn len(&self) -> usize {
        self.set.len()
    }

    pub fn is_empty(&self) -> bool {
        self.set.is_empty()
    }

    pub fn contains(&self, g: &Guid) -> bool {
        self.set.contains(g)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Guid> {
        self.set.iter()
    }

    /// The members' keys, in key order, for a look in update `update`:
    /// pruned of those no longer awake if this is the update's first look,
    /// else with those added since merged in.
    fn keys(
        &mut self,
        update: u64,
        creatures: &Slab<Creature>,
        by_guid: &AHashMap<Guid, usize>,
    ) -> &[usize] {
        if self.pruned != Some(update) {
            self.pruned = Some(update);
            self.added.clear();
            self.keys.clear();
            let keys = &mut self.keys;
            self.set.retain(
                |g| match by_guid.get(g).and_then(|&k| Some((k, creatures.get(k)?))) {
                    Some((k, c)) if awake(c) => {
                        keys.push(k);
                        true
                    }
                    _ => false,
                },
            );
            self.keys.sort_unstable();
        } else if !self.added.is_empty() {
            let few = self.added.len() <= 32;
            let added = self
                .added
                .drain(..)
                .filter_map(|g| by_guid.get(&g).copied());
            // A few go in where they belong; many, all at once.
            if few {
                for k in added {
                    if let Err(i) = self.keys.binary_search(&k) {
                        self.keys.insert(i, k);
                    }
                }
            } else {
                self.keys.extend(added);
                self.keys.sort_unstable();
                self.keys.dedup();
            }
        }
        &self.keys
    }
}

/// What `out` makes of each creature of `set` that `pred` takes, in key
/// order (as a look through every creature goes); members gone, or no
/// longer `kept`, are let go.
fn members_where<T>(
    set: &mut ahash::AHashSet<Guid>,
    creatures: &Slab<Creature>,
    by_guid: &AHashMap<Guid, usize>,
    kept: impl Fn(&Creature) -> bool,
    pred: impl Fn(&Creature) -> bool,
    out: impl Fn(usize, &Creature) -> T,
) -> Vec<T> {
    let mut keys = Vec::with_capacity(set.len());
    set.retain(
        |g| match by_guid.get(g).and_then(|&k| Some((k, creatures.get(k)?))) {
            Some((k, c)) if kept(c) => {
                keys.push(k);
                true
            }
            _ => false,
        },
    );
    keys.sort_unstable();
    keys.into_iter()
        .filter_map(|k| Some((k, creatures.get(k)?)))
        .filter(|(_, c)| pred(c))
        .map(|(k, c)| out(k, c))
        .collect()
}

/// What `out` makes of each creature `pred` takes, looking at every one:
/// what the shortcuts must find, for debug builds' checks.
fn every_creature_where<T>(
    creatures: &Slab<Creature>,
    pred: impl Fn(&Creature) -> bool,
    out: impl Fn(usize, &Creature) -> T,
) -> Vec<T> {
    creatures
        .iter()
        .filter(|(_, c)| pred(c))
        .map(|(k, c)| out(k, c))
        .collect()
}

/// Whether `c` is awake (see `Map::awake`): seen, or in a fight, a threat
/// list held counting as one (it holds those on it in theirs).
pub fn awake(c: &Creature) -> bool {
    !c.observers.is_empty()
        || c.keep_awake
        || c.combat.attacking
        || !c.combat.attackers.is_empty()
        || !c.threat.is_empty()
        || c.evading
        || c.scripted
            .as_deref()
            .is_some_and(|s| s.feign.is_some_and(|f| f.down_at.is_some()))
}

/// Run `f` on the map; a panic in it is logged and the map goes on, so a
/// bad packet or a bug costs one event or one update, not the map.
fn guarded<T>(map: &mut Map, what: &str, f: impl FnOnce(&mut Map) -> T) -> Option<T> {
    match crate::game::supervisor::catch(|| f(map)) {
        Ok(v) => Some(v),
        Err(e) => {
            map.stats.panics += 1;
            if crate::game::supervisor::worth_logging(map.stats.panics) {
                tracing::error!(
                    "{}: {what} panicked: {e}; going on ({} panics)",
                    map.key,
                    map.stats.panics
                );
            }
            None
        }
    }
}

/// Handle one event, under guard: true to stop the actor. A player's
/// packet that panics counts against them.
fn handle_guarded(map: &mut Map, event: MapEvent) -> bool {
    let from = match &event {
        MapEvent::Packet(g, ..) | MapEvent::Heartbeat(g, ..) => Some(*g),
        _ => None,
    };
    #[cfg(all(feature = "world-bench", target_os = "linux"))]
    let _probe = bench_probe::enabled().then(|| {
        let kind = match &event {
            MapEvent::Arrive(a) => match a.kind {
                ArrivalKind::Login(_) => "a login",
                ArrivalKind::Transfer(_) => "a transfer",
            },
            MapEvent::Packet(_, ClientOpcodeMessage::CMSG_MESSAGECHAT(c), ..)
                if c.message.starts_with('.') =>
            {
                bench_probe::intern(c.message.split(' ').next().unwrap_or("."))
            }
            MapEvent::Packet(_, m, ..) => packet_name(m),
            MapEvent::Heartbeat(..) => "MSG_MOVE_HEARTBEAT",
            MapEvent::Disconnect(..) => "a disconnect",
            MapEvent::Call(_) => "a call",
            MapEvent::Shutdown(_) | MapEvent::Stop => "the stop",
        };
        EventProbe(map.key, bench_probe::event_start(), crate::clock::now(), kind)
    });
    match guarded(map, "an event", |m| m.handle_event(event)) {
        Some(stop) => stop,
        None => {
            if let Some(g) = from {
                supervise::packet_panicked(map, g);
            }
            false
        }
    }
}

/// An event's CPU time, for the world benchmark, when it is dropped.
#[cfg(all(feature = "world-bench", target_os = "linux"))]
struct EventProbe(MapKey, bench_probe::Start, Instant, &'static str);

#[cfg(all(feature = "world-bench", target_os = "linux"))]
impl Drop for EventProbe {
    fn drop(&mut self) {
        bench_probe::event_done(self.0, &self.1, crate::clock::since(self.2), self.3);
    }
}

/// `MSG_MOVE_HEARTBEAT`'s opcode.
const MSG_MOVE_HEARTBEAT: u16 = 0xEE;

/// Whether an event runs corked ([`crate::game::conn::Cork`]): a movement
/// packet, whose handling sends to the map's own clients and hands nothing
/// to another task but through what uncorks first ([`Map::take_player`],
/// [`MapHandle::send`], a session's control sent).
fn corks(event: &MapEvent) -> bool {
    match event {
        MapEvent::Packet(_, m, _, _) => movement::is_movement(m),
        // A heartbeat from its session's slot is a movement packet too:
        // uncorked, each went to every observer's queue on its own.
        MapEvent::Heartbeat(..) => true,
        _ => false,
    }
}

/// One event of a burst: a movement packet kept with the burst's others
/// (`moves`), anything else handled, the movement kept so far first. True
/// to stop the actor.
fn dispatch(
    map: &mut Map,
    event: MapEvent,
    moves: &mut Vec<moves::Move>,
    cork: &mut Option<crate::game::conn::Cork>,
    parked: &mut Option<crate::game::conn::Parked>,
) -> bool {
    // Under the movement's cork still: what it sends goes with the rest.
    if !corks(&event) {
        flush_moves(map, moves);
    }
    let feed = map.clients.feed.clone();
    corking(&event, cork, parked, &feed);
    let event = match moves::keep(map, event) {
        Ok(Some(m)) => {
            moves.push(m);
            return false;
        }
        Ok(None) => return false,
        Err(event) => event,
    };
    if handle_guarded(map, event) {
        return true;
    }
    // A client the event held goes as it ends, not at the burst's: what
    // else it is sent waits no longer.
    after_event(map);
    false
}

/// The movement kept, worked out ([`moves::handle_all`]), under guard.
fn flush_moves(map: &mut Map, moves: &mut Vec<moves::Move>) {
    if moves.is_empty() {
        return;
    }
    guarded(map, "a burst's movement", |m| moves::handle_all(m, moves));
    moves.clear();
    after_event(map);
}

/// [`Map::after_events`], under guard (and, for the world benchmark,
/// counted as an event of its own).
pub(crate) fn after_event(map: &mut Map) {
    if map.holding.is_empty() {
        map.uncache_creates();
        return;
    }
    #[cfg(all(feature = "world-bench", target_os = "linux"))]
    let _probe = bench_probe::enabled().then(|| {
        EventProbe(
            map.key,
            bench_probe::event_start(),
            crate::clock::now(),
            "after events",
        )
    });
    guarded(map, "after an event", Map::after_events);
    map.uncache_creates();
}

/// Run a map's actor until it is told to stop.
async fn run(mut map: Map, mut rx: mpsc::UnboundedReceiver<MapEvent>) {
    guarded(&mut map, "populating", |m| {
        let _z = crate::zone!("populate");
        world::populate(m)
    });
    let mut report_at = crate::clock::now() + REPORT_EVERY;
    // `WVS_STATS_FILE`'s numbers, if it is on.
    let mut sampler = crate::game::stats::Sampler::default();
    let mut ticker = crate::clock::interval(UPDATE_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // A run of movement packets' broadcasts, kept past its burst for the
    // next (`[network] broadcast_batch_ms`): pushed at the update, at an
    // event that isn't a movement packet, or once it has waited so long.
    let mut parked: Option<crate::game::conn::Parked> = None;
    // An update has run and no burst of events since: the mailbox's turn,
    // if it has anything (`update_first`).
    let mut events_turn = false;
    loop {
        let flush_at = parked
            .as_ref()
            .map(|p| p.since() + map.batch.window());
        tokio::select! {
            // An update due runs before the next burst of events: the
            // burst's cap (`EVENT_BURST`) is only worth anything if the
            // ticker wins when both are ready (unbiased, it was a coin).
            // But for the burst after each update, which a late map owes
            // its mailbox.
            biased;
            _ = ticker.tick(), if update_first(events_turn, rx.len()) => {
                events_turn = true;
                let began = crate::clock::now();
                // What the update sends each client goes in one push at its
                // end.
                {
                    let cork = match parked.take() {
                        Some(p) => crate::game::conn::Cork::resume(p),
                        None => crate::game::conn::Cork::new(),
                    };
                    cork.feed(&map.clients.feed);
                    guarded(&mut map, "the update", Map::update);
                }
                if map.stopping {
                    break;
                }
                // The window steered by the thread's load: the update and
                // its push taken, then a look once an update.
                let now = crate::clock::now();
                map.batch.took(now - began);
                let batching = map.cfg.broadcast_batch;
                map.batch.look(&batching, now, rx.len(), batch::cpu_share());
                // An update that keeps panicking: a bad state, that a fresh
                // map from the data won't have.
                if supervise::escalated(&map) {
                    map = supervise::restart(map);
                    continue;
                }
                if map.now >= report_at {
                    report_at = map.now + REPORT_EVERY;
                    map.report(rx.len());
                }
                map.plot(rx.len());
                #[cfg(all(feature = "world-bench", target_os = "linux"))]
                if bench_probe::enabled() {
                    bench_probe::mailbox(map.key, rx.len());
                }
                if crate::game::stats::on() {
                    sampler.update(&map, rx.len());
                }
            }
            () = async {
                match flush_at {
                    Some(at) => crate::clock::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {
                let began = crate::clock::now();
                drop(parked.take());
                map.batch.took(crate::clock::since(began));
            }
            event = rx.recv() => {
                let Some(event) = event else { break };
                events_turn = false;
                map.now = crate::clock::now();
                let burst = map.now;
                let sampled = crate::game::stats::on().then_some(map.now);
                // A run of movement packets is corked: what it sends each
                // client goes in one push at the run's end. Any other event
                // goes uncorked, what was corked pushed first: a call's
                // answer, a session told, a client handed on, mustn't
                // overtake what was sent before it.
                let mut cork = None;
                // The burst's movement, kept to be worked out at once
                // (`moves`): before any other event, and at the burst's end.
                let mut moves: Vec<moves::Move> = Vec::new();
                if dispatch(&mut map, event, &mut moves, &mut cork, &mut parked) {
                    break;
                }
                // Drain what else has arrived, a bounded amount, so the
                // update isn't starved: at most 512 events, and none begun
                // past `EVENT_BURST` (a crowd's arrivals, a few ms each,
                // held updates to two or three a second).
                let mut stop = false;
                let mut handled = 1;
                for _ in 0..512 {
                    if crate::clock::since(burst) >= EVENT_BURST {
                        break;
                    }
                    match rx.try_recv() {
                        Ok(event) => {
                            handled += 1;
                            if dispatch(&mut map, event, &mut moves, &mut cork, &mut parked) {
                                stop = true;
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                flush_moves(&mut map, &mut moves);
                // Kept for the next burst, while the batch's time lasts.
                if let Some(c) = cork
                    && !stop
                    && !map.batch.window().is_zero()
                {
                    parked = c.park();
                }
                map.batch.took(crate::clock::since(burst));
                if let Some(at) = sampled {
                    sampler.events(handled, crate::clock::since(at));
                }
                if stop {
                    break;
                }
            }
        }
    }
    drop(parked);
    finish(map, rx).await;
}

/// The cork for `event`: a movement packet's goes on (or takes up what was
/// parked); any other event's is none, what was corked or parked pushed
/// first.
fn corking(
    event: &MapEvent,
    cork: &mut Option<crate::game::conn::Cork>,
    parked: &mut Option<crate::game::conn::Parked>,
    feed: &Arc<crate::game::conn::Feed>,
) {
    if !corks(event) {
        *cork = None;
        *parked = None;
    } else if cork.is_none() {
        let c = match parked.take() {
            Some(p) => crate::game::conn::Cork::resume(p),
            None => crate::game::conn::Cork::new(),
        };
        c.feed(feed);
        *cork = Some(c);
    }
}

/// What a map that has stopped does with what is still sent to it: hands
/// it on ([`hand_on`]), or, as the server shuts down, saves who comes for
/// as long as anyone may ([`let_go_all`]). A player handed to it after its
/// shutdown isn't lost with its queue: their session may have taken them
/// from their old map before the shutdown, and pass them on after.
///
/// A copy that stops otherwise (unloaded, reset) closes its queue first
/// and then reads it to its end: what a handle taken before it stopped
/// sends is either read here and handed on, or refused, and so sent on by
/// the sender ([`deliver`]). Before, a send between the last read and the
/// queue's drop was taken, and dropped with it.
async fn finish(map: Map, mut rx: mpsc::UnboundedReceiver<MapEvent>) {
    if map.realm.maps.is_closed() {
        let (realm, key) = (map.realm.clone(), map.key);
        drop(map);
        let_go_all(realm, key, rx).await;
    } else {
        rx.close();
        let mut rest = Vec::new();
        // Closed, the queue ends once it is empty and no send is under
        // way: a `try_recv` could stop short of one being made.
        while let Some(e) = rx.recv().await {
            rest.push(e);
        }
        hand_on(&map, rest);
    }
}

/// Send a player arriving to `map`: the handle of the map that took them.
/// If its actor has stopped since the handle was taken (a copy unloaded or
/// reset as they were sent its way), they go to the map started again in
/// its place, or, as the server shuts down, to the stand-in that saves
/// them ([`Maps::get`]). `None` if they were let go instead, saved where
/// they were going ([`let_go`]): into a copy its raid's reset took, which
/// would stop again at once. Before, a player sent to a copy that had
/// stopped was dropped with the send, unsaved, still online and in no map.
pub fn deliver(realm: &Arc<Realm>, map: MapHandle, arrival: Box<Arrival>) -> Option<MapHandle> {
    let mut map = map;
    let mut arrival = arrival;
    let online = arrival.online.clone();
    for _ in 0..4 {
        match map.try_arrive(arrival) {
            // The online list names the map as the arrival is sent: a
            // service's call for them, sent after, lands after it, where
            // one sent while it waited in the queue went to the map they
            // had left (review 5's social 8).
            Ok(()) => {
                online.set_map(map.clone());
                return Some(map);
            }
            Err(back) => arrival = back,
        }
        if !realm.maps.is_closed() && crate::game::instances::expired(realm, map.key) {
            break;
        }
        warn!(
            "{} stopped as a player was sent to it; sending them to it again",
            map.key
        );
        map = realm.maps.get(realm, map.key);
    }
    let_go(realm, map.key, MapEvent::Arrive(arrival));
    None
}

/// Run `f` on the map that has the player `g`, if they are online, wherever
/// they are: what a realm-wide service (a guild's ranks, a group's leader,
/// a summons) changes on them. It goes to the map the online list names,
/// and on after them if they have left it by then: to the map it names
/// now, or, while they are on their way from there, through their session,
/// which passes it on behind them (review 5's social 8). Before, a call
/// sent as they changed maps found no one and was lost.
pub fn call_player(realm: &Realm, g: Guid, f: impl FnOnce(&mut Map) + Send + 'static) {
    let Some(o) = realm.registry.online(g) else {
        return;
    };
    o.map().call(after_player(g, Box::new(f), true));
}

/// `f`, run on a map if it has `g`; else, if `follow`, sent on after them
/// ([`call_player`]).
pub(crate) fn after_player(
    g: Guid,
    f: Box<dyn FnOnce(&mut Map) + Send>,
    follow: bool,
) -> impl FnOnce(&mut Map) + Send + 'static {
    move |m| {
        if m.players.contains_key(&g) {
            return f(m);
        }
        if !follow {
            return;
        }
        let Some(o) = m.realm.registry.online(g) else {
            return;
        };
        let there = o.map();
        if !there.same(&m.handle) {
            there.call(after_player(g, f, false));
        } else {
            // Taken out of here and not yet sent on: their session has
            // them on its queue, and passes this on after them.
            crate::game::conn::uncork();
            let _ = o
                .session
                .send(crate::game::session::Control::ToPlayer { guid: g, call: f });
        }
    }
}

/// A map's queue once the server is shutting down, until every handle to
/// it has gone: each player arriving is saved where they were going and
/// let go ([`let_go`]).
async fn let_go_all(realm: Arc<Realm>, key: MapKey, mut rx: mpsc::UnboundedReceiver<MapEvent>) {
    while let Some(e) = rx.recv().await {
        let_go(&realm, key, e);
    }
}

/// What a map that won't take a player does with them, as the server
/// shuts down or into a copy that has gone: one arriving from another map
/// is saved where they were going, and they go offline and their session
/// ends. A shutdown is answered; the rest is dropped.
fn let_go(realm: &Realm, key: MapKey, event: MapEvent) {
    match event {
        MapEvent::Arrive(a) => {
            let Arrival { kind, online } = *a;
            match kind {
                // From the world: they leave it as at a logout.
                ArrivalKind::Transfer(mut p) => {
                    p.row.map = key.map;
                    realm.store.save(p.to_row(crate::clock::now()));
                    social::went_offline(realm, online.guid);
                }
                // Never in it: no one heard they came.
                ArrivalKind::Login(_) => realm.registry.go_offline(online.guid),
            }
            crate::game::conn::uncork();
            let _ = online.session.send(crate::game::session::Control::Kick);
        }
        MapEvent::Shutdown(reply) => {
            let _ = reply.send(());
        }
        _ => {}
    }
}

/// What was sent to a map that has stopped (a copy unloaded or reset as a
/// player was on their way in) isn't lost with it: a player arriving goes
/// on into the map started afresh, or, as the server shuts down, is saved
/// and let go. Before, they were dropped, unsaved and still online.
///
/// The map that takes them tells their session, behind all that was handed
/// on with them ([`Map::handed_on`]): the session's handle is the stopped
/// copy's, and what it sends from then on follows what it sent before.
fn hand_on(map: &Map, rest: Vec<MapEvent>) {
    let rest: Vec<MapEvent> = rest
        .into_iter()
        .filter(|e| !matches!(e, MapEvent::Stop | MapEvent::Shutdown(_)))
        .collect();
    if !rest.iter().any(|e| matches!(e, MapEvent::Arrive(_))) {
        return;
    }
    let realm = &map.realm;
    // Shutting down, or a copy its raid's reset took (which would stop
    // again at once): saved where they were going, and let go.
    if realm.maps.is_closed() || crate::game::instances::expired(realm, map.key) {
        for e in rest {
            let_go(realm, map.key, e);
        }
        return;
    }
    warn!(
        "{} stopped with a player on the way in; starting it again",
        map.key
    );
    let mut next = realm.maps.get(realm, map.key);
    let mut handed = Vec::new();
    for e in rest {
        match e {
            MapEvent::Arrive(a) => {
                let guid = a.online.guid;
                if let Some(h) = deliver(realm, next.clone(), a) {
                    next = h;
                    handed.push(guid);
                }
            }
            e => {
                next.send(e);
            }
        }
    }
    // A copy that won't have this (stopped in turn) hands them on itself,
    // and tells their session from there.
    for guid in handed {
        next.call(move |m| m.handed_on(guid));
    }
}

impl Map {
    pub fn new(key: MapKey, realm: Arc<Realm>, handle: MapHandle) -> Self {
        let now = crate::clock::now();
        let instance = instance_script::State::for_map(&realm.data, key.map, key.instance);
        let profile = MapProfile::new(key, &realm);
        let outdoor = outdoor_pvp::for_map(key, &realm.config().outdoor_pvp);
        let cfg_now = realm.config();
        let record = record::for_new_map(&cfg_now, &realm.data, key.map, key.instance);
        Self {
            key,
            // The generation first: a reload in between is taken again.
            cfg_generation: realm.config_generation(),
            batch: batch::BatchWindow::new(&realm.config().broadcast_batch),
            cfg: realm.config(),
            realm,
            handle,
            players: AHashMap::new(),
            creatures: Slab::new(),
            creature_by_guid: AHashMap::new(),
            gameobjects: Slab::new(),
            gameobject_by_guid: AHashMap::new(),
            touched_objects: Vec::new(),
            values_touched: Vec::new(),
            clients: Default::default(),
            corpses: AHashMap::new(),
            bones: Vec::new(),
            dead_creatures: Vec::new(),
            vendor_stock: AHashMap::new(),
            nav: None,
            terrain: None,
            tiles_unloading: false,
            grid: Grid::new(),
            visibility_dirty: visibility::Dirty::default(),
            taps_stale: false,
            forget: AHashMap::new(),
            batches: AHashMap::new(),
            create_cache: AHashMap::new(),
            shared_frames: update::SharedFrames::default(),
            shared_values: values::Shared::default(),
            shared_packets: Vec::new(),
            stats: MapStats::default(),
            started: now,
            now,
            next_creature_counter: 1,
            next_object_counter: 1,
            own_counters: ahash::AHashSet::new(),
            next_spline_id: 1,
            member_stats_at: crate::clock::now(),
            member_stats_last: crate::clock::now(),
            member_stats_epoch: crate::clock::now(),
            empty_since: None,
            stopping: false,
            battleground: battleground::for_map(key, crate::clock::now()),
            valley: (key == MapKey::world(battleground::AV_MAP)).then(Default::default),
            globals: Vec::new(),
            loot_state: Default::default(),
            outdoor,
            scripts: Default::default(),
            bosses: Default::default(),
            instance,
            ai_spawned: Vec::new(),
            despawns: event_ai::Despawns::default(),
            by_spawn: AHashMap::new(),
            object_resets: Vec::new(),
            script_groups: AHashMap::new(),
            left_groups: Default::default(),
            acting_leaders: AHashMap::new(),
            script_acting: AHashMap::new(),
            held_slaves: Default::default(),
            pools: AHashMap::new(),
            map_events: Default::default(),
            spells: Default::default(),
            awake: Awake::default(),
            aura_index: Default::default(),
            pets: ahash::AHashSet::new(),
            charging: ahash::AHashSet::new(),
            casting: ahash::AHashSet::new(),
            fleeing: ahash::AHashSet::new(),
            calling: ahash::AHashSet::new(),
            short: creature_combat::Short::default(),
            escorts: Vec::new(),
            rifts: AHashMap::new(),
            rifts_checked_at: None,
            magnets: AHashMap::new(),
            speakers: AHashMap::new(),
            camps: AHashMap::new(),
            arena: Default::default(),
            objects: Default::default(),
            hyperspawn: Default::default(),
            holding: Vec::new(),
            let_go_after_steps: false,
            fresh: Vec::new(),
            lost_sight: Vec::new(),
            trigger_cooldowns: AHashMap::new(),
            leashes: Default::default(),
            guards: Default::default(),
            health: Default::default(),
            record,
            profile,
            #[cfg(test)]
            faults: Default::default(),
        }
    }

    /// Milliseconds since the map started: the server's clock in movement
    /// packets.
    pub fn server_ms(&self) -> u32 {
        self.now.duration_since(self.started).as_millis() as u32
    }

    /// Whether what `from` sent for `guid` is theirs to act on: not if
    /// another login has taken the player over since (`login::take_over`),
    /// when it is the old client's, sent before its session heard.
    pub fn from_their_session(
        &self,
        guid: Guid,
        from: &tokio::sync::mpsc::UnboundedSender<crate::game::session::Control>,
    ) -> bool {
        let theirs = self
            .players
            .get(&guid)
            .is_none_or(|p| p.online.session.same_channel(from));
        if !theirs {
            tracing::debug!("{guid}: dropped what their old session sent after the takeover");
        }
        theirs
    }

    /// Handle one event; true to stop the actor.
    fn handle_event(&mut self, event: MapEvent) -> bool {
        self.stats.events += 1;
        match event {
            MapEvent::Arrive(a) => {
                let _z = crate::zone!("arrival");
                self.arrive(*a)
            }
            MapEvent::Packet(guid, msg, from, _room) => {
                let _z = crate::tracy::on()
                    .then(|| crate::tracy::Zone::named("packet", packet_name(&msg)));
                #[cfg(test)]
                if self.faults.any() {
                    self.faults.check(&format!("packets of {guid}"));
                }
                if self.from_their_session(guid, &from) {
                    self.handle_packet(guid, msg)
                }
            }
            MapEvent::Heartbeat(guid, beat, from, _room) => {
                let _z = crate::tracy::on()
                    .then(|| crate::tracy::Zone::named("packet", "MSG_MOVE_HEARTBEAT"));
                #[cfg(test)]
                if self.faults.any() {
                    self.faults.check(&format!("packets of {guid}"));
                }
                // Taken whoever it is from: the slot is free for the next.
                let info = beat.take();
                if let Some(info) = info
                    && self.from_their_session(guid, &from)
                {
                    self.handle_packet(
                        guid,
                        ClientOpcodeMessage::MSG_MOVE_HEARTBEAT(
                            wow_world_messages::vanilla::MSG_MOVE_HEARTBEAT_Client { info },
                        ),
                    )
                }
            }
            MapEvent::Disconnect(guid, from) => {
                let _z = crate::zone!("disconnect");
                if self.from_their_session(guid, &from) {
                    self.handle_disconnect(guid)
                }
            }
            MapEvent::Call(f) => {
                let _z = crate::zone!("call");
                f(self)
            }
            // A copy stopped from outside (a reset) with players still in
            // it: one whose arrival was in its queue, ahead of the stop,
            // that the reset didn't see. They don't go with it: each is
            // saved and goes back to the character screen, as at a map's
            // restart (`supervise::restart`). Before, the actor ended with
            // them inside, unsaved and still online.
            MapEvent::Stop => {
                let guids: Vec<Guid> = self.players.keys().copied().collect();
                if !guids.is_empty() {
                    warn!(
                        "{} stopped with {} players in it; saved and back to the character screen",
                        self.key,
                        guids.len()
                    );
                }
                for g in guids {
                    supervise::send_to_screen(self, g);
                }
                return true;
            }
            // Each player saved under a guard of their own: a panic for one
            // costs only their save. Before, it unwound the loop, and every
            // player after them went unsaved.
            MapEvent::Shutdown(reply) => {
                let guids: Vec<Guid> = self.players.keys().copied().collect();
                for g in guids {
                    supervise::save_at_shutdown(self, g);
                }
                let _ = reply.send(());
                return true;
            }
        }
        false
    }

    /// A player's client has gone: they stay in the world as they are,
    /// fighting and attackable, for [`RealmConfig::disconnect_linger`]
    /// (mangos's `SetOffline`, `ShouldDisconnect`'s 60 s), for a login of
    /// theirs to take them over (`login::take_over`); then they leave,
    /// saved. Their friends hear they have gone at once, as mangos's
    /// `SetOffline` tells them. A second word of it changes nothing: the
    /// linger runs from the first, through a change of map. Before, they
    /// left at once, so closing the client ended a fight lost.
    pub fn handle_disconnect(&mut self, guid: Guid) {
        let now = self.now;
        let Some(p) = self.players.get(&guid) else {
            return;
        };
        if self.cfg.disconnect_linger.is_zero() || p.linger_until.is_some_and(|t| t <= now) {
            return self.leave_now(guid);
        }
        self.start_linger(guid);
    }

    /// Their linger starts, if it hasn't and there is one: a client gone,
    /// or replaced by another connection of the account, which has the
    /// linger to take them over (mangos's `SetOffline` as a new socket
    /// takes the session).
    pub fn start_linger(&mut self, guid: Guid) {
        let linger = self.cfg.disconnect_linger;
        let until = self.now + linger;
        let Some(p) = self.players.get_mut(&guid) else {
            return;
        };
        if linger.is_zero() || p.linger_until.is_some() {
            return;
        }
        debug!("{}'s client has gone from {}; lingering", p.name, self.key);
        p.linger_until = Some(until);
        social::friends_told_offline(&self.realm, guid);
    }

    /// A player leaves the world now, saved: kicked, or at their linger's
    /// end.
    pub fn leave_now(&mut self, guid: Guid) {
        if let Some(p) = self.depart(guid) {
            debug!("{} left {}", p.name, self.key);
            self.save_and_go_offline(p);
        }
    }

    /// Take a player leaving the world out of the map: released first if
    /// dead and not released (`death::release_at_logout`).
    pub fn depart(&mut self, guid: Guid) -> Option<Player> {
        death::release_at_logout(self, guid);
        self.take_player(guid)
    }

    /// A player handed on to this map by a copy that stopped as they were on
    /// their way in, everything sent after them with them ([`hand_on`]):
    /// their session, whose handle is the stopped copy's, hears that this
    /// map has them, and sends their packets here. One whose session has
    /// gone leaves, saved, as at a disconnect: theirs went to the copy that
    /// had stopped. One gone on from here was passed to the session by the
    /// map they left ([`Map::teleport_with`]).
    fn handed_on(&mut self, guid: Guid) {
        let Some(p) = self.players.get(&guid) else {
            return;
        };
        crate::game::conn::uncork();
        let told = p
            .online
            .session
            .send(crate::game::session::Control::HandedOn {
                guid,
                map: self.handle.clone(),
            });
        if told.is_err() {
            self.handle_disconnect(guid);
        }
    }

    fn arrive(&mut self, arrival: Arrival) {
        let Arrival { kind, online } = arrival;
        online.set_map(self.handle.clone());
        if self.key.instance != 0 {
            crate::game::instances::arrived(&self.realm, self.key, online.guid);
        }
        match kind {
            ArrivalKind::Login(row) => {
                let mut p = Player::from_row(&self.realm.data.clone(), *row, online, self.now);
                p.row.map = self.key.map;
                let guid = p.guid;
                items::on_login(&mut p, &self.realm.data.clone());
                let mailed = inventory::unusable_off_on_login(&mut p, &self.realm.data.clone());
                if !mailed.is_empty() {
                    p.save_at = self.now;
                }
                for item in mailed {
                    inventory::mail_back(&self.realm, guid, item);
                }
                item_rules::at_login(self, &mut p);
                crate::game::transports::place_aboard(&self.realm, &mut p);
                login::send_login(self, &mut p);
                crate::game::instances::send_saved(&self.realm, p.guid, &p.outbound);
                let corpse = p.row.state.corpse;
                if p.row.state.dead {
                    match corpse {
                        Some(c) => {
                            death::become_ghost(&mut p, self.now);
                            let cg = guid::corpse(guid::counter(guid));
                            if c.map == self.key.map && !self.corpses.contains_key(&cg) {
                                let at = wow_world_messages::vanilla::Vector3d {
                                    x: c.x,
                                    y: c.y,
                                    z: c.z,
                                };
                                let corpse =
                                    death::Corpse::new(&self.realm.data, &p, at, c.orientation);
                                self.add_corpse(corpse);
                            }
                        }
                        // No body (died and logged out before releasing,
                        // or it is bones): up again, at half their health
                        // and mana (mangos's `LoadCorpse`,
                        // `ResurrectPlayer(0.5)`).
                        None => {
                            p.row.state.dead = false;
                            use crate::game::fields::{
                                UNIT_FIELD_HEALTH, UNIT_FIELD_MAXHEALTH, UNIT_FIELD_MAXPOWER1,
                                UNIT_FIELD_POWER1,
                            };
                            let f = &mut p.fields;
                            let max = f.get_u32(UNIT_FIELD_MAXHEALTH);
                            f.set_u32(UNIT_FIELD_HEALTH, (max / 2).max(1));
                            let mana = f.get_u32(UNIT_FIELD_MAXPOWER1);
                            f.set_u32(UNIT_FIELD_POWER1, mana / 2);
                        }
                    }
                }
                let at = p.position();
                self.insert_player(p);
                // They and those about them are told of each other at the
                // update's visibility; what names anyone there (their
                // pet's bar) waits for it.
                self.hold_near(guid, at);
                eviction::logged_in(self, guid);
                spells::apply_passives(self, guid);
                spell_areas::reconcile(self, guid);
                // A flight first: a pet waits for its landing, never
                // called out to be sent away (Thistle Tea's
                // `restore_companion` with a taxi route unfinished).
                npc::resume_flight(self, guid);
                pets::owner_arrived(self, guid);
                social::logged_in(self, guid);
                self.visibility_dirty.insert(guid);
            }
            ArrivalKind::Transfer(mut p) => {
                eviction::transferred(&self.realm, &mut p, self.key);
                p.row.map = self.key.map;
                p.move_check = None;
                p.fall_from = None;
                p.awaiting_worldport = true;
                p.worldport_sent = Some(self.now);
                p.teleport = None;
                // Aboard a transport, the client is told its place on deck
                // (mangos's `TeleportTo` with a transport).
                let (position, orientation) = match p.movement.flags.get_on_transport() {
                    Some(t) => (t.transport.position, t.transport.orientation),
                    None => (p.position(), p.movement.orientation),
                };
                // What the client was told to do on the old map, it can't
                // acknowledge on this one.
                p.outbound.forget_orders();
                p.outbound
                    .send(&wow_world_messages::vanilla::SMSG_NEW_WORLD {
                        map: crate::game::map::movement::map_enum(self.key.map),
                        position,
                        orientation,
                    });
                crate::game::instances::send_saved(&self.realm, p.guid, &p.outbound);
                let guid = p.guid;
                self.insert_player(*p);
                corpses::arrived(self, guid);
                pets::owner_arrived(self, guid);
            }
        }
    }

    pub(crate) fn insert_player(&mut self, mut p: Player) {
        p.known.clear();
        p.observers.clear();
        // A bank opened in another world is shut (Thistle Tea's
        // worldport).
        p.misc.banker = None;
        p.cell = grid::cell_of(p.position().x, p.position().y);
        p.vis_anchor = p.position();
        p.side_cell = None;
        // The client's first move is checked from where it came in.
        p.move_check = Some((p.position(), self.now));
        self.grid.insert(p.guid, p.cell);
        self.clients.renew(p.guid);
        // The registry's zone (`/who`, the zone's weather and channels) is
        // theirs from the start: a zone never left was never told it.
        if p.zone != 0 {
            p.online
                .zone
                .store(p.zone, std::sync::atomic::Ordering::Relaxed);
        }
        self.players.insert(p.guid, p);
    }

    /// Take a player out of the map: every client that knows them forgets
    /// them, and they forget everything.
    pub fn take_player(&mut self, guid: Guid) -> Option<Player> {
        #[cfg(test)]
        if self.faults.any() {
            self.faults.check(&format!("take {guid}"));
        }
        // Their cast or channel ends, and the creatures they fought forget
        // them (mangos's `RemoveFromWorld`: the cast interrupted, the
        // hostile references deleted), as a death has them forgotten.
        if self.caster(guid).is_some_and(|c| c.casting.is_some()) {
            spells::interrupt(self, guid);
        }
        ai::forget(self, guid);
        objects::owner_leaving(self, guid);
        captured::leaving(self, guid);
        pets::owner_leaving(self, guid);
        spells::single_target::caster_gone(self, guid);
        battleground::departing(self, guid);
        // A loot window open closes, as at a logout: a lock opened is shut
        // again, a pocket's leftovers kept, an item's loot gone.
        if let Some(target) = self.players.get(&guid).and_then(|p| p.looting) {
            loot::release(self, guid, target);
        }
        duel::left(self, guid, true);
        trade::cancel(
            self,
            guid,
            wow_world_messages::vanilla::SMSG_TRADE_STATUS_TradeStatus::TargetLogout,
        );
        // A bind waiting for its area is told as it stands: the tile it
        // waits for comes in to this map, not where they go.
        npc::bind_waited(self, guid, true);
        self.let_go(guid);
        let mut p = self.players.remove(&guid)?;
        self.grid.remove(guid, p.cell);
        self.visibility_dirty.remove(&guid);
        self.batches.remove(&guid);
        self.forget.remove(&guid);
        for observer in p.observers.drain() {
            if let Some(o) = self.players.get_mut(&observer) {
                o.known.remove(&guid);
                self.forget.entry(observer).or_default().push(guid);
            }
        }
        for known in p.known.drain() {
            self.remove_observer(known, guid);
        }
        // What was corked goes before they go: to another map, which sends
        // them its own, or out of the world, their session told; and their
        // index is let go only then.
        crate::game::conn::uncork();
        self.clients.release(guid);
        Some(p)
    }

    /// Store a player's character and take them off the online list.
    pub fn save_and_go_offline(&mut self, mut p: Player) {
        #[cfg(test)]
        if self.faults.any() {
            self.faults.check(&format!("save {}", p.guid));
        }
        let row = p.to_row(self.now);
        self.realm.store.save(row);
        account_data::flush(&self.realm, &mut p, self.now);
        social::went_offline(&self.realm, p.guid);
    }

    /// Save the players and records an item or money just moved between,
    /// in one transaction (`Store::save_together`), so that a crash after
    /// it neither loses nor copies what moved. Each player's periodic save
    /// waits its interval again.
    pub fn save_together(&mut self, players: &[Guid], records: crate::game::store::Records) {
        let now = self.now;
        let mut rows = Vec::with_capacity(players.len());
        for &guid in players {
            pets::sync_record(self, guid);
            if let Some(p) = self.players.get_mut(&guid) {
                rows.push(p.to_row(now));
                p.save_at = now + self.cfg.save_interval;
            }
        }
        self.realm.store.save_together(rows, records);
    }

    pub fn save_player(&mut self, guid: Guid) {
        pets::sync_record(self, guid);
        let now = self.now;
        if let Some(p) = self.players.get_mut(&guid) {
            let row = p.to_row(now);
            p.save_at = now + self.cfg.save_interval;
            self.realm.store.save(row);
            account_data::flush(&self.realm, p, now);
        }
    }

    /// Tracy's plots of the map, once a second while Tracy is on.
    fn plot(&mut self, queued: usize) {
        let Some(p) = &mut self.profile else {
            return;
        };
        if self.now < p.plot_at {
            return;
        }
        p.plot_at = self.now + Duration::from_secs(1);
        let outbound: usize = self
            .players
            .values()
            .map(|p| p.outbound.queued_bytes())
            .sum();
        p.players.set(self.players.len() as f64);
        p.awake.set(self.awake.len() as f64);
        p.mailbox.set(queued as f64);
        p.outbound.set(outbound as f64);
    }

    /// The map's numbers for the last while: players, creatures, update
    /// times and the events waiting.
    fn report(&mut self, queued: usize) {
        let s = &mut self.stats;
        if self.players.is_empty() && s.window_max < UPDATE_INTERVAL {
            *s = MapStats {
                updates: s.updates,
                events: s.events,
                last_update: s.last_update,
                max_update: s.max_update,
                panics: s.panics,
                quarantined: s.quarantined,
                restarts: s.restarts,
                ..Default::default()
            };
            return;
        }
        let avg = s.window_total.as_secs_f64() * 1000.0 / f64::from(s.window_updates.max(1));
        info!(
            "{}: {} players, {} creatures, {} objects; updates {:.2} ms average, {:.1} ms at most; {} events waiting",
            self.key,
            self.players.len(),
            self.creatures.len(),
            self.gameobjects.len(),
            avg,
            s.window_max.as_secs_f64() * 1000.0,
            queued,
        );
        s.window_updates = 0;
        s.window_total = Duration::ZERO;
        s.window_max = Duration::ZERO;
    }

    /// A copy empty long enough unloads.
    fn unload_if_empty(&mut self) {
        if self.key.instance == 0 {
            return;
        }
        if !self.players.is_empty() {
            self.empty_since = None;
            return;
        }
        // Just emptied: the save is touched, so the realm's sweep counts
        // its empty time from now, as this copy's own clock does.
        if self.empty_since.is_none() {
            crate::game::instances::touch(&self.realm, self.key);
        }
        let since = *self.empty_since.get_or_insert(self.now);
        // One its raid's reset took goes at once.
        if crate::game::instances::expired(&self.realm, self.key)
            || self.now.duration_since(since) >= self.cfg.instance_unload
        {
            self.realm.maps.stop(self.key);
            crate::game::instances::unloaded(&self.realm, self.key);
            crate::game::battlegrounds::closed(&self.realm, self.key);
            self.stopping = true;
        }
    }

    /// Send a player to `key` at `position`, within this map or to another.
    /// A map named without its copy is this copy when it is this map (a
    /// spell's place within a dungeon, BWL's orb), or the player's copy of
    /// another.
    ///
    /// It ends the player's fight (mangos's `TeleportTo` without
    /// `TELE_TO_NOT_LEAVE_COMBAT`); [`Map::near_teleport`] and
    /// [`Map::teleport_with`] are the teleports that may keep it.
    pub fn teleport(
        &mut self,
        guid: Guid,
        key: MapKey,
        position: wow_world_messages::vanilla::Vector3d,
        orientation: f32,
    ) {
        self.teleport_with(guid, key, position, orientation, false);
    }

    /// A teleport within this map that keeps the player's fight if it is
    /// shorter than [`NEAR_TELEPORT_KEEPS_COMBAT`] (mangos's
    /// `NearTeleportTo`): a spell's (Blink, a teleport to its caster or
    /// its place on this map), Stuck's, a chair's.
    pub fn near_teleport(
        &mut self,
        guid: Guid,
        position: wow_world_messages::vanilla::Vector3d,
        orientation: f32,
    ) {
        let keep = self.position_of(guid).is_some_and(|at| {
            let (dx, dy, dz) = (at.x - position.x, at.y - position.y, at.z - position.z);
            dx * dx + dy * dy + dz * dz < NEAR_TELEPORT_KEEPS_COMBAT * NEAR_TELEPORT_KEEPS_COMBAT
        });
        let key = self.key;
        self.teleport_with(guid, key, position, orientation, keep);
    }

    /// [`Map::teleport`], keeping the player's fight if `keep_combat` and
    /// the teleport is within this map (mangos's
    /// `TELE_TO_NOT_LEAVE_COMBAT`, which a far teleport ignores).
    pub fn teleport_with(
        &mut self,
        guid: Guid,
        key: MapKey,
        position: wow_world_messages::vanilla::Vector3d,
        orientation: f32,
        keep_combat: bool,
    ) {
        let mut key = key;
        if key.instance == 0 && key.map == self.key.map {
            key = self.key;
        }
        if key.instance == 0 && key.map != self.key.map {
            let gm = self.players.get(&guid).is_some_and(|p| p.gm);
            match crate::game::instances::key_for(&self.realm, guid, gm, key.map) {
                Ok(k) => key = k,
                Err(refused) => {
                    if let Some(p) = self.players.get(&guid) {
                        match refused {
                            // 1.12's is the reason's byte alone, as
                            // mangos-zero's SendTransferAborted and Thistle
                            // Tea write it.
                            crate::game::instances::Refused::Abort(reason) => p.outbound.send(
                                &wow_world_messages::vanilla::SMSG_TRANSFER_ABORTED { reason },
                            ),
                            crate::game::instances::Refused::Message(message) => p.outbound.send(
                                &wow_world_messages::vanilla::SMSG_AREA_TRIGGER_MESSAGE { message },
                            ),
                            crate::game::instances::Refused::RaidGroupOnly => p.outbound.send(
                                &wow_world_messages::vanilla::SMSG_RAID_GROUP_ONLY {
                                    homebind_timer: 0,
                                    error: wow_world_messages::vanilla::RaidGroupError::Required,
                                },
                            ),
                        };
                    }
                    return;
                }
            }
        }
        // What a teleport ends, and leaving the map: a player's cast under
        // way too (Thistle Tea's `disengage_for_world_transition`), and a
        // flight (its `cancel_authoritative_movement`).
        npc::cancel_flight(self, guid);
        // The player's fight ends, but not their pet's (mangos's
        // `CombatStop`, not `CombatStopWithPets`): the creatures keep them
        // on their lists, and a blow puts them back in it. An arena's
        // free-for-all grace ends with it; a Blink out of the pit (which
        // keeps the fight) keeps it, as a walk out does.
        if self.players.contains_key(&guid) && (key != self.key || !keep_combat) {
            combat::leave_combat(self, guid);
            pvp::teleported(self, guid);
        }
        crate::game::map::spells::interrupts::teleported(self, guid);
        if self.players.contains_key(&guid)
            && self.caster(guid).is_some_and(|c| c.casting.is_some())
        {
            crate::game::map::spells::interrupt(self, guid);
        }
        if key == self.key {
            pets::teleporting(self, guid, position);
            movement::teleport_within(self, guid, position, orientation);
            return;
        }
        crate::game::map::spells::interrupts::changed_map(self, guid);
        let Some(p) = self.players.get(&guid) else {
            return;
        };
        self.record(|| record::Ev::Tele {
            g: guid,
            from: p.position(),
            to: position,
            map: key.map,
        });
        p.outbound
            .send(&wow_world_messages::vanilla::SMSG_TRANSFER_PENDING {
                map: movement::map_enum(key.map),
                has_transport: None,
            });
        let Some(mut p) = self.take_player(guid) else {
            return;
        };
        p.movement.position = position;
        p.movement.orientation = orientation;
        p.movement.flags = wow_world_messages::vanilla::MovementInfo_MovementFlags::empty();
        // A logout under way goes on in the new map, as mangos's session
        // timer does through a teleport: it is due when it was, and a
        // cancel there undoes it (`login::arrived` roots the client again).
        // Before, it was dropped and its stun and root left: the player
        // came in stunned, and a cancel had nothing to cancel.
        let session = p.online.session.clone();
        crate::game::session::transfer(&self.realm, &session, p, key);
    }

    /// The update: timers, visibility, and the changed fields of
    /// everything, to every client that should hear of them.
    pub fn update(&mut self) {
        let _frame = crate::tracy::Frame::begin(self.profile.as_ref().map(|p| p.frame));
        let z = crate::zone!("update");
        z.value(u64::from(self.key.map));
        let started = crate::clock::now();
        self.now = started;
        self.stats.updates += 1;
        // A test's update that takes two of its intervals, so that one is
        // always due.
        #[cfg(test)]
        if self.faults.any() && self.faults.refuses("a slow update") {
            std::thread::sleep(crate::clock::real(UPDATE_INTERVAL * 2));
        }
        // A reload's settings, if there was one: one atomic load, and the
        // lock only after a reload.
        let generation = self.realm.config_generation();
        if generation != self.cfg_generation {
            self.cfg_generation = generation;
            self.cfg = self.realm.config();
        }
        #[cfg(all(feature = "world-bench", target_os = "linux"))]
        let probe = bench_probe::enabled().then(bench_probe::start);

        // Each step under its own guard: one that panics costs itself,
        // this once, and the rest (the flushes most of all) go on. Up to
        // visibility's, each lets go of the clients it held that have
        // frames waiting (`Map::let_go_waiting`).
        self.let_go_after_steps = true;
        self.step("players", Map::update_players);
        // The tiles read since the last update, for all that follows.
        self.step("tiles", tiles::update);
        self.step("gear", inventory::sync_gear_all);
        self.step("misc", misc::update);
        self.step("players' combat", combat::update_players);
        self.step("players' motion", player_motion::update);
        self.step("intoxication", intoxication::update);
        self.step("item scripts", item_scripts::update);
        self.step("pvp", pvp::update);
        self.step("outdoor pvp", outdoor_pvp::update);
        self.step("arena", arena::update);
        self.step("flights", npc::update_flights);
        self.step("spells", spells::update);
        self.step("auras", auras::update);
        self.step("boss mechanics", boss_mechanics::update);
        self.step("loot", loot::update);
        self.step("quest timers", quests::update_timers);
        self.step("items", items::update);
        self.step("enchantments", enchant::update);
        self.step("scripts", scripts::update);
        self.step("despawns", event_ai::update_despawns);
        self.step("instance script", instance_script::update);
        self.step("map events", map_events::update);
        self.step("object scripts", scripts::update_objects);
        self.step("objects", objects::update);
        self.step("member stats", social::push_member_stats);
        self.step("duels", duel::update);
        self.step("trades", trade::update);
        self.step("battleground", battleground::update);
        self.step("bones", bones::update);
        self.step("eviction", eviction::update);
        self.step("unloading", Map::unload_if_empty);
        self.step("pets", pets::update);
        self.step("charges", charge::update);
        self.step("creatures", ai::update_creatures);
        self.step("creatures' combat", combat::update_creatures);
        self.step("escorts", escorts::update);
        self.step("elemental invasion", crate::game::elemental::update);
        self.step("ghost magnets", crate::game::ghost_magnet::update);
        self.step("cheer speakers", crate::game::cheer_speakers::update);
        self.step("necrotic camps", necrotic_camps::update);
        self.step("the dead", ai::update_dead);
        self.let_go_after_steps = false;
        self.step("visibility", visibility::refresh_dirty);
        self.step("quest objects", quests::update_objects);
        self.step("forgets", Map::flush_forgets);
        self.step("held", Map::release_held);
        self.step("values", Map::flush_values);
        self.step("batches", Map::flush_batches);
        self.step("record", record::update);
        self.create_cache.clear();
        self.shared_frames.clear();

        let took = crate::clock::since(started);
        self.stats.last_update = took;
        self.stats.window_updates += 1;
        self.stats.window_total += took;
        self.stats.window_max = self.stats.window_max.max(took);
        self.stats.max_update = self.stats.max_update.max(took);
        #[cfg(all(feature = "world-bench", target_os = "linux"))]
        if let Some(start) = probe {
            bench_probe::update_done(self, took, start);
        }
        if took > UPDATE_INTERVAL {
            warn!(
                "{} update took {} ms ({} players, {} creatures)",
                self.key,
                took.as_millis(),
                self.players.len(),
                self.creatures.len()
            );
        }
    }

    fn update_players(&mut self) {
        let now = self.now;
        let mut logouts = Vec::new();
        let mut gone = Vec::new();
        let mut saves = Vec::new();
        for p in self.players.values_mut() {
            if p.logout_at.is_some_and(|t| t <= now) {
                logouts.push(p.guid);
                continue;
            }
            if p.linger_until.is_some_and(|t| t <= now) {
                gone.push(p.guid);
                continue;
            }
            if p.teleport
                .is_some_and(|t| now.duration_since(t.since) > TELEPORT_TIMEOUT)
            {
                p.teleport = None;
            }
            if p.save_at <= now {
                saves.push(p.guid);
            }
        }
        for g in logouts {
            login::complete_logout(self, g);
        }
        for g in gone {
            self.leave_now(g);
        }
        for g in saves {
            self.save_player(g);
        }
        login::kick_unloaded(self);
        stats::regen(self);
    }

    /// What each client is to forget, from what it was told this update:
    /// an object it had at the update's start is forgotten (first, before
    /// any create), and what it won't have at the end is dropped from its
    /// batch. One it learned of and lost within the update is neither.
    fn flush_forgets(&mut self) {
        let mut forget = std::mem::take(&mut self.forget);
        for (observer, guids) in forget.drain() {
            self.settle_forgets(observer, &guids);
        }
        self.forget = forget;
    }

    /// [`Map::flush_forgets`] for one observer, whose blocks go now.
    fn settle_forgets(&mut self, observer: Guid, guids: &[Guid]) {
        let Some(p) = self.players.get(&observer) else {
            return;
        };
        // Each forget took it from `known`, each create put it there.
        let mut forgets: smallvec::SmallVec<[(Guid, u32); 4]> = smallvec::SmallVec::new();
        if guids.len() <= 16 {
            // Mostly one or two: by looks, without a map.
            for &g in guids {
                match forgets.iter_mut().find(|(f, _)| *f == g) {
                    Some(f) => f.1 += 1,
                    None => forgets.push((g, 1)),
                }
            }
        } else {
            let mut counts: ahash::AHashMap<Guid, usize> =
                ahash::AHashMap::with_capacity(guids.len());
            for &g in guids {
                let i = *counts.entry(g).or_insert_with(|| {
                    forgets.push((g, 0));
                    forgets.len() - 1
                });
                forgets[i].1 += 1;
            }
        }
        let batch = self.batches.entry(observer).or_default();
        batch.settle_forgets(&forgets, |g| p.known.contains(&g));
    }

    /// From now until its creates go, what is sent to `observer`'s client
    /// waits behind them: it is to be told of an object (it was just
    /// introduced, or one has come into the map near it), so nothing
    /// naming the object reaches it first. One awaiting a worldport gets
    /// no creates, and what it is sent goes at once.
    pub fn hold(&mut self, observer: Guid) {
        if let Some(p) = self.players.get(&observer)
            && !p.awaiting_worldport
            && p.outbound.hold()
        {
            self.holding.push((observer, p.outbound.clone()));
        }
    }

    /// [`Map::hold`] every client near `at`, where `object` has come into
    /// the map (or a player has come to): those its visibility will tell of
    /// it, at the end of the event at hand ([`Map::after_events`]) or at
    /// the update's.
    pub fn hold_near(&mut self, object: Guid, at: wow_world_messages::vanilla::Vector3d) {
        if self.players.is_empty() {
            return;
        }
        self.fresh.push(object);
        let keep = visibility::radius(self) + visibility::MARGIN;
        let near: Vec<Guid> = self
            .grid
            .around(at.x, at.y, keep)
            .filter(|g| guid::is_player(*g))
            .collect();
        for g in near {
            self.hold(g);
        }
    }

    /// The held clients' creates (and forgets, first), then what waited for
    /// them; their values follow in the update's batches, after, as for
    /// everyone. A client nothing waited for keeps its blocks for the one
    /// batch.
    fn release_held(&mut self) {
        let mut held = Held(std::mem::take(&mut self.holding));
        // Those with frames waiting: their batches framed together, what
        // none shares compressed across the visibility threads (a crowd
        // held by a volley of spell areas has hundreds), then each let go
        // in turn, its creates first.
        let mut waiting: Vec<usize> = Vec::new();
        let mut batches: Vec<Batch> = Vec::new();
        for (k, (g, out)) in held.0.iter().enumerate() {
            if out.has_held()
                && let Some(b) = self.batches.remove(g)
            {
                waiting.push(k);
                batches.push(b);
            }
        }
        let pool = self.encode_pool();
        let framed = self.shared_frames.finish_all(batches, pool);
        let mut firsts: Vec<Vec<Arc<[u8]>>> = vec![Vec::new(); held.0.len()];
        for (k, frames) in waiting.into_iter().zip(framed) {
            firsts[k] = frames;
        }
        for ((_, out), first) in held.0.drain(..).zip(firsts) {
            out.release(first);
        }
    }

    /// The threads a crowd's packets are compressed on: visibility's
    /// (`[visibility] refresh_threads`), or none.
    pub(crate) fn encode_pool(&self) -> Option<&'static rayon::ThreadPool> {
        let threads = self.cfg.visibility_threads;
        (threads != 1).then(|| visibility::pool(threads)).flatten()
    }

    /// After one of the update's steps before its visibility: a client the
    /// step held (a stealthed pet striking from its prowl, seen by a crowd
    /// at once) that has frames waiting gets its forgets and creates now,
    /// then what waited, as it would at the "held" step, rather than
    /// having every broadcast of the update's later steps copied into its
    /// hold one by one (a crowd of 1,600 held through a pets' step: 50,000
    /// frames, 40 ms each way). Each client's packets come in the same
    /// order: its creates before anything naming what they create. One
    /// with nothing waiting stays held, its blocks for the update's one
    /// batch, as at the "held" step; and none goes while something put in
    /// the map waits for the update's visibility (`fresh`), as those held
    /// near it wait for its create.
    pub(crate) fn let_go_waiting(&mut self) {
        if self.holding.is_empty() || !self.fresh.is_empty() {
            return;
        }
        let _z = crate::zone!("held after a step");
        let mut kept = Vec::new();
        let mut going = Held(Vec::new());
        for (g, out) in std::mem::take(&mut self.holding) {
            if out.has_held() {
                going.0.push((g, out));
            } else {
                kept.push((g, out));
            }
        }
        self.holding = kept;
        let mut batches: Vec<Batch> = Vec::with_capacity(going.0.len());
        for (g, _) in &going.0 {
            if let Some(guids) = self.forget.remove(g) {
                self.settle_forgets(*g, &guids);
            }
            batches.push(self.batches.remove(g).unwrap_or_default());
        }
        let pool = self.encode_pool();
        let framed = self.shared_frames.finish_all(batches, pool);
        for ((_, out), first) in going.0.drain(..).zip(framed) {
            out.release(first);
        }
    }

    /// After an event (a packet, a call) between updates: a client it held
    /// needn't wait for the update. The objects it brought into the map (or
    /// the players it placed) are seen now, whole, as the event left them, and each held client gets its creates and forgets,
    /// then what waited: held to the update, it would hold what other tasks
    /// send it (the session's name queries) too. One near a creature yet to
    /// have its first turn stays held, its blocks for the update.
    pub(crate) fn after_events(&mut self) {
        if self.holding.is_empty() {
            return;
        }
        let _z = crate::zone!("held after events");
        // A creature whose first turn (its spawned events) is still to come
        // is seen at the update, after it, so that no one can start on it
        // before; those near it wait for that.
        let mut waiting = ahash::AHashSet::new();
        for g in std::mem::take(&mut self.fresh) {
            if self.ai_spawned.contains(&g) {
                if let Some(at) = self.position_of(g) {
                    let keep = visibility::radius(self) + visibility::MARGIN;
                    waiting.extend(
                        self.grid
                            .around(at.x, at.y, keep)
                            .filter(|o| guid::is_player(*o)),
                    );
                }
                self.fresh.push(g);
            } else if self.visibility_dirty.remove(&g) {
                visibility::refresh(self, g);
            }
        }
        let z = crate::zone!("after events: let go");
        z.value(self.holding.len() as u64);
        let mut pending = Held(std::mem::take(&mut self.holding));
        while let Some((g, out)) = pending.0.pop() {
            if waiting.contains(&g) {
                self.holding.push((g, out));
                continue;
            }
            let one = Held(vec![(g, out)]);
            if let Some(guids) = self.forget.remove(&g) {
                self.settle_forgets(g, &guids);
            }
            let first = match self.batches.remove(&g) {
                Some(b) => b.finish_shared(&mut self.shared_frames),
                None => Vec::new(),
            };
            one.0[0].1.release(first);
        }
    }

    /// A player leaving the map: what waited for their creates goes now, so
    /// that what the map sent them last (a transfer, a logout) isn't left
    /// behind. The creates themselves are dropped with the map they were
    /// of, as ever (the client forgets that map's objects).
    pub(crate) fn let_go(&mut self, guid: Guid) {
        let Some(i) = self.holding.iter().position(|(g, _)| *g == guid) else {
            return;
        };
        let (_, out) = self.holding.swap_remove(i);
        out.release(Vec::new());
    }

    fn flush_values(&mut self) {
        self.shared_values.clear();
        self.shared_packets.clear();
        let batches = &mut self.batches;
        let shared = &mut self.shared_values;
        let table = &self.clients;
        let realm = &self.realm;
        let z = crate::zone!("values: players");
        for p in self.players.values_mut() {
            if p.awaiting_worldport {
                continue;
            }
            for item in &mut p.items {
                if let Some(block) =
                    update::values_block(item.guid, &item.fields, Visibility::Owner)
                {
                    batches.entry(p.guid).or_default().push(&block);
                }
                item.fields.clear_dirty();
            }
            if !p.fields.is_dirty() {
                continue;
            }
            if let Some(block) = update::values_block(p.guid, &p.fields, Visibility::Owner) {
                batches.entry(p.guid).or_default().push(&block);
            }
            if !p.observers.is_empty() {
                // A quest log slot's id changed: the group's members get it
                // too, in a block of their own (mangos's
                // `UF_FLAG_GROUP_ONLY`); a Hunter's Mark shows to its
                // hunter alone (`views`).
                let mates = if crate::game::fields::group_only_dirty(&p.fields) {
                    realm.social.groups.lock().others(p.guid)
                } else {
                    Vec::new()
                };
                p.views_told = views::tell_player(batches, shared, table, p, &mates);
            } else {
                p.views_told = views::Viewers::of_player(p);
            }
            p.fields.clear_dirty();
        }
        drop(z);
        let z = crate::zone!("values: game objects");
        // Only a game object changed since the last flush can have dirty
        // fields; in key order, as a look through every one goes.
        let mut touched = std::mem::take(&mut self.touched_objects);
        touched.sort_unstable();
        touched.dedup();
        for k in touched {
            let Some(o) = self.gameobjects.get_mut(k) else {
                continue;
            };
            if !o.fields.is_dirty() {
                continue;
            }
            if !o.observers.is_empty()
                && let Some(block) = update::values_block(o.guid, &o.fields, Visibility::Public)
            {
                shared.tell(o.guid, None, o.cell, block, o.observers.clients(table));
            }
            o.fields.clear_dirty();
        }
        debug_assert!(
            self.gameobjects.iter().all(|(_, o)| !o.fields.is_dirty()),
            "{}: a game object changed, but not through Map::gameobject_mut",
            self.key
        );
        drop(z);
        // The creatures had to change since the last flush, for their
        // dirty flags: each observer's own view of its tap, marks,
        // owner-only fields and Empathy (`views`). In key order, as a look
        // through every one goes; and through every one after a group's
        // roster changed, when whose kill a creature is may have changed
        // with nothing done to it.
        let z = crate::zone!("values: creatures");
        let regrouped = std::mem::take(&mut self.taps_stale);
        let mut touched = std::mem::take(&mut self.values_touched);
        debug_assert!(
            self.creatures.iter().all(|(_, c)| c.values_touched
                || (!c.fields.is_dirty() && c.tapped_by == c.tap_told)),
            "{}: a creature changed, but not through Map::creature_mut",
            self.key
        );
        let mut flush = |c: &mut Creature| {
            c.values_touched = false;
            let tap_changed =
                c.tapped_by != c.tap_told || (regrouped && tap::regrouped(realm, c));
            if !c.fields.is_dirty() && !tap_changed {
                return;
            }
            if c.observers.is_empty() {
                c.views_told = views::Viewers::of_creature(c);
                if tap_changed {
                    c.tap_shown = tap::holders(realm, c);
                }
            } else {
                let (viewers, shown) =
                    views::tell_creature(realm, batches, shared, table, c, tap_changed);
                c.views_told = viewers;
                if let Some(shown) = shown {
                    c.tap_shown = shown;
                }
            }
            c.tap_told = c.tapped_by;
            c.fields.clear_dirty();
        };
        z.value(touched.len() as u64);
        if regrouped {
            for (_, c) in self.creatures.iter_mut() {
                flush(c);
            }
        } else {
            // A key twice: its creature gone since, and another under it.
            touched.sort_unstable();
            touched.dedup();
            for &k in &touched {
                if let Some(c) = self.creatures.get_mut(k) {
                    flush(c);
                }
            }
        }
        touched.clear();
        self.values_touched = touched;
        drop(z);
        // The blocks told alike, in packets shared among their observers;
        // the rest of them into batches, before those are framed.
        let pool = self.encode_pool();
        self.shared_packets = self
            .shared_values
            .plan(&self.clients, pool, &mut self.batches);
    }

    fn flush_batches(&mut self) {
        // Each client's batch framed, what none shares compressed across
        // the visibility threads (a crowd's creates); then sent, each
        // client's in its order.
        let mut to: Vec<Guid> = Vec::with_capacity(self.batches.len());
        let mut batches: Vec<Batch> = Vec::with_capacity(self.batches.len());
        for (guid, batch) in self.batches.drain() {
            if self.players.contains_key(&guid) {
                to.push(guid);
                batches.push(batch);
            }
        }
        let pool = self.encode_pool();
        let framed = self.shared_frames.finish_all(batches, pool);
        for (guid, frames) in to.into_iter().zip(framed) {
            let Some(p) = self.players.get(&guid) else {
                continue;
            };
            for frame in frames {
                p.outbound.send_frame(frame);
            }
        }
        // After each client's own: what it has of the values told alike.
        for (frame, to) in std::mem::take(&mut self.shared_packets) {
            self.broadcast(&frame, &to);
        }
    }

    /// `object` has jumped (a teleport): a create of it built before shows
    /// it where it was, and is built again.
    pub fn uncache_create(&mut self, object: Guid) {
        self.create_cache.remove(&object);
    }

    /// The creates built for an event's newcomers are of that event: the
    /// next may move what they show, and nothing would tell an observer
    /// introduced from the cache that it is elsewhere.
    fn uncache_creates(&mut self) {
        if !self.create_cache.is_empty() {
            self.create_cache.clear();
        }
    }

    /// The create block for `object` as a stranger sees it, built once per
    /// update (or event).
    pub fn public_create(&mut self, object: Guid) -> Option<Arc<[u8]>> {
        if let Some(b) = self.create_cache.get(&object) {
            return Some(b.clone());
        }
        let now = self.now;
        let block: Arc<[u8]> = if guid::is_player(object) {
            let p = self.players.get(&object)?;
            Arc::from(views::stranger_create(p.create_for_others(now)))
        } else if guid::is_unit(object) {
            let c = self.creature(object)?;
            Arc::from(views::stranger_create(c.create(now)))
        } else if guid::is_game_object(object) {
            let g = self.gameobject(object)?;
            Arc::from(update::create_block(&g.create(), Visibility::Public))
        } else if guid::is_corpse(object) {
            let c = self.corpses.get(&object)?;
            Arc::from(update::create_block(&c.create(), Visibility::Public))
        } else if spells::dynamic::is_dynamic_object(object) {
            let d = self.spells.dynamic.get(&object)?;
            Arc::from(update::create_block(&d.create(), Visibility::Public))
        } else {
            return None;
        };
        self.create_cache.insert(object, block.clone());
        Some(block)
    }

    pub fn creature(&self, guid: Guid) -> Option<&Creature> {
        self.creature_by_guid
            .get(&guid)
            .and_then(|k| self.creatures.get(*k))
    }

    pub fn creature_mut(&mut self, guid: Guid) -> Option<&mut Creature> {
        let k = *self.creature_by_guid.get(&guid)?;
        self.creature_at_mut(k)
    }

    /// The creature under `key` of `Map::creatures`, to change: noted for
    /// the next flush of values (`values_touched`), which looks only at
    /// those had this way. Nothing else may change a creature's fields or
    /// its tap.
    pub fn creature_at_mut(&mut self, key: usize) -> Option<&mut Creature> {
        self.touch_creature(key);
        self.creatures.get_mut(key)
    }

    /// [`Map::creature_at_mut`]'s note alone, for one that takes the
    /// creature from `Map::creatures` itself, to hold it beside another of
    /// the map's parts (its navmesh).
    pub fn touch_creature(&mut self, key: usize) {
        if let Some(c) = self.creatures.get_mut(key)
            && !c.values_touched
        {
            c.values_touched = true;
            self.values_touched.push(key);
        }
    }

    /// The navmesh, where the tiles under `at` are in (or aren't in the
    /// bake): `None` with no navmesh, or while one of those tiles is being
    /// read (it is asked for), when a caller does as it would with none.
    pub fn nav_at(
        &mut self,
        at: &[wow_world_messages::vanilla::Vector3d],
    ) -> Option<&mut nav::Nav> {
        let nav = self.nav.as_mut()?;
        nav.ready_at(at).then_some(nav)
    }

    /// `g`, a creature, moves though no one sees it (`on`), or as any
    /// creature (see `awake`).
    pub fn keep_awake(&mut self, g: Guid, on: bool) {
        let Some(c) = self.creature_mut(g) else {
            return;
        };
        c.keep_awake = on;
        if on {
            self.awake.insert(g);
        }
    }

    /// `g`, if a creature, may be in a fight from now (see `awake`).
    pub fn note_fighting(&mut self, g: Guid) {
        if self.creature_by_guid.contains_key(&g) {
            self.awake.insert(g);
        }
    }

    /// Whether `pred` takes any awake creature: [`Self::awake_where`],
    /// stopping at the first (debug builds check it against a look through
    /// every creature, so `pred` takes only creatures that are awake).
    pub fn awake_any(&mut self, pred: impl Fn(&Creature) -> bool) -> bool {
        let creatures = &self.creatures;
        let any = self
            .awake
            .keys(self.stats.updates, creatures, &self.creature_by_guid)
            .iter()
            .filter_map(|&k| creatures.get(k))
            .any(&pred);
        debug_assert_eq!(
            any,
            self.creatures.iter().any(|(_, c)| pred(c)),
            "{}: a creature is awake but not in Map::awake",
            self.key
        );
        any
    }

    /// What `out` makes of each awake creature `pred` takes, in the order
    /// of a look through every creature, which is what debug builds check
    /// it finds (so `pred` takes only creatures that are awake). The
    /// update's first look lets go of those no longer awake ([`Awake`]).
    pub fn awake_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let creatures = &self.creatures;
        let found: Vec<T> = self
            .awake
            .keys(self.stats.updates, creatures, &self.creature_by_guid)
            .iter()
            .filter_map(|&k| Some((k, creatures.get(k)?)))
            .filter(|(_, c)| pred(c))
            .map(|(k, c)| out(k, c))
            .collect();
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature is awake but not in Map::awake",
            self.key
        );
        found
    }

    /// [`Map::awake_where`] for the pets (`pets`): `pred` takes only
    /// creatures that are one.
    pub fn pets_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            &mut self.pets,
            &self.creatures,
            &self.creature_by_guid,
            |c| c.pet.is_some(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature is a pet but isn't in Map::pets",
            self.key
        );
        found
    }

    /// [`Map::awake_where`] for the creatures charging (`charging`): `pred`
    /// takes only creatures on a charge.
    pub fn charging_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            &mut self.charging,
            &self.creatures,
            &self.creature_by_guid,
            |c| c.engagement.charge.is_some(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature charges but isn't in Map::charging",
            self.key
        );
        found
    }

    /// [`Map::awake_where`] for the creatures casting (`casting`): `pred`
    /// takes only creatures with a cast under way.
    pub fn casting_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            &mut self.casting,
            &self.creatures,
            &self.creature_by_guid,
            |c| c.caster.casting.is_some(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature casts but isn't in Map::casting",
            self.key
        );
        found
    }

    /// `g` may flee from now (`Engagement::flee`): noted before it is set.
    pub fn note_fleeing(&mut self, g: Guid) {
        self.fleeing.insert(g);
    }

    /// [`Map::awake_where`] for the creatures fleeing (`fleeing`): `pred`
    /// takes only creatures in a flight.
    pub fn fleeing_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            &mut self.fleeing,
            &self.creatures,
            &self.creature_by_guid,
            |c| c.engagement.flee.is_some(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature flees but isn't in Map::fleeing",
            self.key
        );
        found
    }

    /// [`Map::awake_where`] for the creatures with a call for help on its
    /// way (`calling`): `pred` takes only creatures with one.
    pub fn calling_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            &mut self.calling,
            &self.creatures,
            &self.creature_by_guid,
            |c| !c.engagement.assist.is_empty(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature calls for help but isn't in Map::calling",
            self.key
        );
        found
    }

    /// [`Map::awake_where`] for the creatures short of health or mana
    /// (`short`): `pred` takes only creatures whose fields are below their
    /// maximum.
    pub fn short_where<T: PartialEq + std::fmt::Debug>(
        &mut self,
        pred: impl Fn(&Creature) -> bool,
        out: impl Fn(usize, &Creature) -> T,
    ) -> Vec<T> {
        let found = members_where(
            self.short.members(),
            &self.creatures,
            &self.creature_by_guid,
            |c| c.fields.below_max(),
            &pred,
            &out,
        );
        debug_assert_eq!(
            found,
            every_creature_where(&self.creatures, &pred, &out),
            "{}: a creature is short of health or mana but isn't in Map::short",
            self.key
        );
        found
    }

    pub fn gameobject(&self, guid: Guid) -> Option<&GameObject> {
        self.gameobject_by_guid
            .get(&guid)
            .and_then(|k| self.gameobjects.get(*k))
    }

    pub fn gameobject_mut(&mut self, guid: Guid) -> Option<&mut GameObject> {
        let k = *self.gameobject_by_guid.get(&guid)?;
        self.touched_objects.push(k);
        self.gameobjects.get_mut(k)
    }

    /// The counter for a new creature of the map's own (a summon, a guard
    /// called, a GM's spawn): marked `0x80_0000`, and none a creature on
    /// the map has. As mangos gives each map its own counters over the 24
    /// bits a GUID with an entry holds, but where mangos stops the server
    /// when they run out, this one comes round, past those in use.
    pub fn creature_counter(&mut self) -> u32 {
        self.own_counter(false, OWN_MARK)
    }

    /// [`Map::creature_counter`] for a pet, guardian or totem: marked
    /// `0xA0_0000`, from the creatures' count.
    pub fn pet_counter(&mut self) -> u32 {
        self.own_counter(false, PET_MARK)
    }

    /// [`Map::creature_counter`] for a game object of the map's own (a
    /// bobber, a trap, a flag), from a count of the objects' own.
    pub fn object_counter(&mut self) -> u32 {
        self.own_counter(true, OWN_MARK)
    }

    fn own_counter(&mut self, object: bool, mark: u32) -> u32 {
        // The bits below the mark's lowest are the count's.
        let span = mark.isolate_lowest_one() - 1;
        for _ in 0..=span {
            let next = if object {
                &mut self.next_object_counter
            } else {
                &mut self.next_creature_counter
            };
            let n = (*next).clamp(1, OWN_MARK - 1);
            *next = if n >= OWN_MARK - 1 { 1 } else { n + 1 };
            let counter = ((n - 1) % span + 1) | mark;
            if !self.own_counters.contains(&(object, counter)) {
                return counter;
            }
        }
        tracing::error!(
            "{}: all {span} counters of the map's own {} are in use; one is given twice",
            self.key,
            if object { "objects" } else { "creatures" }
        );
        1 | mark
    }

    /// `g`'s counter, when it is one of the map's own ([`Map::own_counter`]).
    fn own_counter_of(g: Guid) -> Option<u32> {
        let counter = (g.guid() & u64::from(crate::game::guid::ENTRY_COUNTER_MAX)) as u32;
        (counter & OWN_MARK != 0).then_some(counter)
    }

    pub fn add_creature(&mut self, mut c: Creature) -> Guid {
        c.spawned_at = Some(self.now);
        let guid = c.guid;
        let cell = c.cell;
        if let Some(n) = Self::own_counter_of(guid) {
            self.own_counters.insert((false, n));
        }
        if let Some(s) = c.spawn_guid {
            self.by_spawn.insert(s, guid);
        }
        // Its spawned events, and its summoner's hearing of it.
        let summoned = c.scripted.as_deref().is_some_and(|s| s.summoner.is_some());
        if event_ai::has_events_entry(&self.realm.data, c.entry)
            || self.instance.script.is_some()
            || summoned
            || crate::game::fireworks::is_guy(c.entry)
        {
            self.ai_spawned.push(guid);
        }
        // Under its new key (a member before under another, it may be woken
        // later by `insert`, which would add nothing).
        if awake(&c) || self.awake.contains(&guid) {
            self.awake.arrive(guid);
        }
        // Whatever auras it comes with, and whatever was kept of one that
        // went under its GUID: looked at afresh. It stood in no walk.
        self.aura_index.touch(guid, false);
        if c.pet.is_some() {
            self.pets.insert(guid);
        }
        if c.engagement.charge.is_some() {
            self.charging.insert(guid);
        }
        if c.caster.casting.is_some() {
            self.casting.insert(guid);
        }
        self.despawns.arrived(guid, c.scripted.as_deref());
        if c.engagement.flee.is_some() {
            self.fleeing.insert(guid);
        }
        if !c.engagement.assist.is_empty() {
            self.calling.insert(guid);
        }
        self.short.arrived(&mut c);
        self.leashes.arrived(&c);
        let at = c.position;
        if self.record.is_some() && c.spawn_guid.is_none() {
            let by = c
                .scripted
                .as_deref()
                .and_then(|s| s.summoner)
                .or(c.owner)
                .unwrap_or_else(|| c.fields.get_guid(crate::game::fields::UNIT_FIELD_SUMMONEDBY));
            let entry = c.entry;
            self.record(|| record::Ev::Summon { g: guid, by, entry });
        }
        // New, its fields are to be told (or, unseen, settled) at the
        // next flush.
        c.values_touched = true;
        let key = self.creatures.insert(c);
        self.values_touched.push(key);
        self.creature_by_guid.insert(guid, key);
        self.grid.insert(guid, cell);
        self.visibility_dirty.insert(guid);
        // What names it (its summoner's bar, its first words) waits for
        // its create, at the update's visibility.
        self.hold_near(guid, at);
        spawn_auras::apply(self, guid);
        guid
    }

    pub fn add_gameobject(&mut self, g: GameObject) -> Guid {
        let guid = g.guid;
        let cell = g.cell;
        let at = g.position;
        let entry = g.entry;
        if let Some(n) = Self::own_counter_of(guid) {
            self.own_counters.insert((true, n));
        }
        if g.kind == objects::GO_TRAP {
            self.objects
                .trap_added(guid, grid::cell_of(at.x, at.y));
        }
        let key = self.gameobjects.insert(g);
        self.touched_objects.push(key);
        self.gameobject_by_guid.insert(guid, key);
        self.grid.insert(guid, cell);
        self.visibility_dirty.insert(guid);
        self.hold_near(guid, at);
        crate::game::cheer_speakers::added(self, guid, entry);
        instance_script::object_added(self, guid);
        necrotic_camps::added(self, guid, entry);
        guid
    }

    pub fn remove_gameobject(&mut self, guid: Guid) -> Option<GameObject> {
        crate::game::cheer_speakers::removed(self, guid);
        necrotic_camps::removed(self, guid);
        let key = self.gameobject_by_guid.remove(&guid)?;
        if let Some(n) = Self::own_counter_of(guid) {
            self.own_counters.remove(&(true, n));
        }
        let mut g = self.gameobjects.try_remove(key)?;
        if g.kind == objects::GO_TRAP {
            self.objects
                .trap_removed(guid, grid::cell_of(g.position.x, g.position.y));
        }
        // A script's lock goes with it: one back again starts as its
        // template has it.
        self.objects.lock_overrides.remove(&guid);
        self.grid.remove(guid, g.cell);
        for o in g.observers.drain() {
            if let Some(p) = self.players.get_mut(&o) {
                p.known.remove(&guid);
                self.forget.entry(o).or_default().push(guid);
            }
        }
        Some(g)
    }

    /// A creature leaves the map for good; its summoner hears of it, if it
    /// hasn't already (its corpse gone), as Thistle Tea's summons tell
    /// theirs as their process ends: while it is still here, so that the
    /// event's conditions on it read it as it was (vmangos's
    /// `SummonedCreatureDespawn` before the summon leaves the world).
    pub fn remove_creature(&mut self, guid: Guid) -> Option<Creature> {
        // Charmed or possessed, its master has their own back.
        pets::leaving(self, guid);
        let heard = self
            .creature(guid)
            .filter(|c| !c.despawned)
            .and_then(|c| Some((c.scripted.as_deref()?.summoner?, c.entry)));
        if let Some((s, entry)) = heard {
            // Told once: what the event does can't tell it again.
            if let Some(c) = self.creature_mut(guid) {
                c.despawned = true;
            }
            event_ai::summoned_despawned(self, s, guid, entry);
        }
        let c = self.take_creature(guid)?;
        crate::game::omen::left(self, guid, c.entry);
        Some(c)
    }

    /// A creature out of the map, telling no one.
    fn take_creature(&mut self, guid: Guid) -> Option<Creature> {
        let key = self.creature_by_guid.remove(&guid)?;
        if let Some(n) = Self::own_counter_of(guid) {
            self.own_counters.remove(&(false, n));
        }
        let mut c = self.creatures.try_remove(key)?;
        self.despawns.left(guid, c.scripted.as_deref());
        if let Some(s) = c.spawn_guid
            && self.by_spawn.get(&s) == Some(&guid)
        {
            self.by_spawn.remove(&s);
        }
        creature_groups::gone(self, guid);
        loot::forget_pockets(self, guid);
        // What a taunt or a Fade held on it, or it on another, goes too.
        spells::threat_sync::gone(self, guid);
        // What it cast that is on its way, and what is on its way to it.
        spells::unit_gone(self, guid);
        self.grid.remove(guid, c.cell);
        for o in c.observers.drain() {
            if let Some(p) = self.players.get_mut(&o) {
                p.known.remove(&guid);
                self.forget.entry(o).or_default().push(guid);
            }
        }
        Some(c)
    }

    /// The position of any object in the map.
    pub fn position_of(&self, object: Guid) -> Option<wow_world_messages::vanilla::Vector3d> {
        if guid::is_player(object) {
            self.players.get(&object).map(|p| p.position())
        } else if guid::is_unit(object) {
            self.creature(object).map(|c| c.position)
        } else if guid::is_game_object(object) {
            self.gameobject(object).map(|g| g.position)
        } else if guid::is_corpse(object) {
            self.corpses.get(&object).map(|c| c.position)
        } else if spells::dynamic::is_dynamic_object(object) {
            self.spells.dynamic.get(&object).map(|d| d.position)
        } else {
            None
        }
    }

    /// The players whose clients know `object`.
    pub fn observers(&self, object: Guid) -> Option<&observers::Observers> {
        if guid::is_player(object) {
            self.players.get(&object).map(|p| &p.observers)
        } else if guid::is_unit(object) {
            self.creature(object).map(|c| &c.observers)
        } else if guid::is_game_object(object) {
            self.gameobject(object).map(|g| &g.observers)
        } else if guid::is_corpse(object) {
            self.corpses.get(&object).map(|c| &c.observers)
        } else if spells::dynamic::is_dynamic_object(object) {
            self.spells.dynamic.get(&object).map(|d| &d.observers)
        } else {
            None
        }
    }

    pub fn observers_mut(&mut self, object: Guid) -> Option<&mut observers::Observers> {
        if guid::is_player(object) {
            self.players.get_mut(&object).map(|p| &mut p.observers)
        } else if guid::is_unit(object) {
            self.creature_mut(object).map(|c| &mut c.observers)
        } else if guid::is_game_object(object) {
            self.gameobject_mut(object).map(|g| &mut g.observers)
        } else if guid::is_corpse(object) {
            self.corpses.get_mut(&object).map(|c| &mut c.observers)
        } else if spells::dynamic::is_dynamic_object(object) {
            self.spells
                .dynamic
                .get_mut(&object)
                .map(|d| &mut d.observers)
        } else {
            None
        }
    }

    /// `observer` no longer knows `object`.
    pub fn remove_observer(&mut self, object: Guid, observer: Guid) {
        let (i, table) = (self.clients.get(observer), self.clients.id);
        if let Some(o) = self.observers_mut(object) {
            o.take(&observer, i, table);
        }
    }

    /// `observer` knows `object` now.
    pub fn add_observer(&mut self, object: Guid, observer: Guid) {
        let (i, table) = (self.clients.index_of(observer), self.clients.id);
        if let Some(o) = self.observers_mut(object) {
            o.add(observer, i, table);
        }
    }

    /// Send `frame` to every client that knows `object`, and to the object
    /// itself if it is a player and `to_self` is set.
    pub fn send_to_observers(&self, object: Guid, frame: &Arc<[u8]>, to_self: bool) {
        if to_self && let Some(p) = self.players.get(&object) {
            p.outbound.send_frame(frame.clone());
        }
        let z = crate::zone!("observers: clients");
        let Some(observers) = self.observers(object) else {
            return;
        };
        if observers.is_empty() {
            return;
        }
        let to = observers.clients(&self.clients);
        drop(z);
        self.broadcast(frame, &to);
    }

    /// `frame` to the clients `to` ([`crate::game::conn::broadcast`]).
    pub fn broadcast(&self, frame: &Arc<[u8]>, to: &Arc<crate::game::conn::Clients>) {
        crate::game::conn::broadcast(&self.clients.feed, frame, to, |i| {
            let g = self.clients.guid(i)?;
            self.players.get(&g).map(|p| p.outbound.clone())
        });
    }

    /// A player's movement packet to those who see them: as
    /// [`Map::send_to_observers`], but with `[visibility]
    /// distant_move_yards` set, a heartbeat goes to an observer past those
    /// yards only once in `distant_move_every` (the mover's count of
    /// heartbeats); every other movement packet to everyone.
    pub fn send_move(&mut self, mover: Guid, frame: &Arc<[u8]>) {
        let (yards, every) = (self.cfg.distant_move_yards, self.cfg.distant_move_every);
        let heartbeat =
            frame.len() >= 4 && u16::from_le_bytes([frame[2], frame[3]]) == MSG_MOVE_HEARTBEAT;
        if !heartbeat || yards <= 0.0 || every <= 1 {
            return self.send_to_observers(mover, frame, false);
        }
        let Some(p) = self.players.get_mut(&mover) else {
            return;
        };
        p.misc.heartbeats = p.misc.heartbeats.wrapping_add(1);
        if p.misc.heartbeats % every == 0 {
            return self.send_to_observers(mover, frame, false);
        }
        let at = p.position();
        let far = yards * yards;
        let p = &self.players[&mover];
        let near: Vec<Guid> = p
            .observers
            .iter()
            .filter(|g| {
                self.players.get(g).is_some_and(|o| {
                    let d = o.position();
                    (d.x - at.x).powi(2) + (d.y - at.y).powi(2) + (d.z - at.z).powi(2) <= far
                })
            })
            .copied()
            .collect();
        // Their indices under one take of the table's lock, not one each.
        let mut to = crate::game::conn::Clients::default();
        self.clients.insert_all(&mut to, &near);
        self.broadcast(frame, &Arc::new(to));
    }

    /// As [`Map::send_to_observers`], but not to `except`: a moved unit's
    /// movement isn't told back to the client that moved it (mangos's
    /// `SendMessageToAllWhoSeeMeMove` with its skipped player).
    pub fn send_to_observers_but(
        &self,
        object: Guid,
        frame: &Arc<[u8]>,
        to_self: bool,
        except: Guid,
    ) {
        if to_self
            && object != except
            && let Some(p) = self.players.get(&object)
        {
            p.outbound.send_frame(frame.clone());
        }
        let Some(observers) = self.observers(object) else {
            return;
        };
        if observers.is_empty() {
            return;
        }
        let mut to = observers.clients(&self.clients);
        if observers.contains(&except) {
            let mut but = (*to).clone();
            but.remove(self.clients.index_of(except));
            to = Arc::new(but);
        }
        self.broadcast(frame, &to);
    }

    /// Players within `radius` yards of `at`, in three dimensions (Thistle
    /// Tea's `nearby_players`, mangos's `MessageDistDeliverer`).
    pub fn players_near(
        &self,
        at: wow_world_messages::vanilla::Vector3d,
        radius: f32,
    ) -> Vec<Guid> {
        let r2 = radius * radius;
        self.grid
            .around(at.x, at.y, radius)
            .filter(|g| guid::is_player(*g))
            .filter(|g| {
                self.players.get(g).is_some_and(|p| {
                    let d = p.position();
                    (d.x - at.x).powi(2) + (d.y - at.y).powi(2) + (d.z - at.z).powi(2) <= r2
                })
            })
            .collect()
    }

    pub fn player(&self, guid: Guid) -> Option<&Player> {
        self.players.get(&guid)
    }

    pub fn player_mut(&mut self, guid: Guid) -> Option<&mut Player> {
        self.players.get_mut(&guid)
    }

    /// A system message to one player.
    pub fn system_message(&self, guid: Guid, text: &str) {
        if let Some(p) = self.players.get(&guid) {
            chat::send_system(&p.outbound, text);
        }
    }
}

/// A client packet's opcode, by name, for Tracy's zones and the bench's
/// probe: wow_messages's `Display` of it, kept once for each name.
/// wow_messages names a movement packet from the client
/// `MSG_MOVE_HEARTBEAT_Client`; the opcode is `MSG_MOVE_HEARTBEAT`.
pub fn packet_name(m: &ClientOpcodeMessage) -> &'static str {
    use std::fmt::Write;
    static NAMES: parking_lot::RwLock<Option<ahash::AHashSet<&'static str>>> =
        parking_lot::RwLock::new(None);
    let mut name = smallvec::SmallVec::<[u8; 64]>::new();
    struct Bytes<'a>(&'a mut smallvec::SmallVec<[u8; 64]>);
    impl Write for Bytes<'_> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.extend_from_slice(s.as_bytes());
            Ok(())
        }
    }
    let _ = write!(Bytes(&mut name), "{m}");
    let name = std::str::from_utf8(&name).unwrap_or("a packet");
    let name = name.strip_suffix("_Client").unwrap_or(name);
    if let Some(n) = NAMES.read().as_ref().and_then(|n| n.get(name)) {
        return n;
    }
    let mut names = NAMES.write();
    let names = names.get_or_insert_with(Default::default);
    if let Some(n) = names.get(name) {
        return n;
    }
    let leaked: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.insert(leaked);
    leaked
}

#[cfg(test)]
mod corking_tests {
    use super::*;

    /// An update due goes before the events waiting, but for once after
    /// each update, when there are any: a map always late reads its
    /// mailbox between its updates, and one with nothing waiting never
    /// puts an update off.
    #[test]
    fn an_update_due_goes_first_but_for_the_mailboxs_turn() {
        assert!(update_first(false, 0));
        assert!(update_first(false, 300), "a burst was taken since the last update");
        assert!(update_first(true, 0), "nothing waits");
        assert!(!update_first(true, 1), "the mailbox's turn");
    }

    /// A heartbeat that came through its session's slot runs corked, as
    /// the movement packets do: uncorked, a crowd's heartbeats went to
    /// every observer's queue one by one (the 2,000 drill's dearest cost).
    #[test]
    fn movement_and_heartbeats_run_corked_and_nothing_else() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let info = wow_world_messages::vanilla::MovementInfo::default();
        let beat = MapEvent::Heartbeat(
            Guid::new(1),
            Arc::new(Heartbeat::new(info)),
            tx.clone(),
            None,
        );
        assert!(corks(&beat));
        let moved = MapEvent::Packet(
            Guid::new(1),
            ClientOpcodeMessage::MSG_MOVE_SET_FACING(
                wow_world_messages::vanilla::MSG_MOVE_SET_FACING_Client { info },
            ),
            tx.clone(),
            None,
        );
        assert!(corks(&moved));
        let other = MapEvent::Packet(
            Guid::new(1),
            ClientOpcodeMessage::CMSG_PLAYED_TIME,
            tx,
            None,
        );
        assert!(!corks(&other));
        assert!(!corks(&MapEvent::Stop));
    }
}
