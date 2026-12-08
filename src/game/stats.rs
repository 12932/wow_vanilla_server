//! A load test's numbers, a JSON line a second, to the file `WVS_STATS_FILE`
//! names (none without it): for each map, its players, the creatures awake,
//! the events waiting, every update's time, the time its events took, and
//! its biggest and total outbound queues; for the realm, the players online,
//! the packets in and out and the bytes out, the clients disconnected (by
//! why), the process's CPU time and its RSS. Tracy has the same and more,
//! but needs its tools and a profiler connected; this needs nothing, and
//! costs a relaxed load an update and an event while off.
//!
//! A line: `{"t":12.0,"unix":1792571234.5,"online":880,"packets_in":..,"packets_out":..,
//! "bytes_out":..,"heartbeats_coalesced":..,"packets_held_back":..,"disconnects":{"budget":0,"flood":0,"stall":0},
//! "cpu_secs":..,"rss_kb":..,"maps":[{"map":1,"instance":0,"players":880,
//! "awake":312,"mailbox":0,"updates_us":[..],"events":4400,"events_us":..,
//! "biggest_queue":..,"queued":..,"visibility_waiting":..,"steps_us":{"visibility":..},
//! "batch_ms":10.0,"batch_busy":0.42,"batch_cpu":0.31,"hot_pockets":0}]}`, its
//! counters since start-up (the reader takes differences), `updates_us` the second's;
//! `visibility_waiting` the most objects an update of the second left for the next to work out (over
//! `[visibility] refresh_budget_ms`, or marked after its visibility); `batch_ms` the map's broadcast
//! window as the second ends, `batch_busy` the smoothed share of its thread's time that steers it,
//! `batch_cpu` the server's smoothed CPU share over its cores, which steers it too; `hot_pockets` hyperspawn's
//! pockets on the map at a factor of 2 or more.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::game::Realm;
use crate::game::map::{Map, MapKey};

/// The environment variable naming the file.
pub const VAR: &str = "WVS_STATS_FILE";

static ON: AtomicBool = AtomicBool::new(false);

/// Bytes written to all clients since start-up, their headers too.
pub static BYTES_OUT: AtomicU64 = AtomicU64::new(0);
/// Clients disconnected for going over their outbound byte budget, for
/// sending too fast (the flood guard's), and for taking nothing for a while.
pub static BUDGET: AtomicU64 = AtomicU64::new(0);
pub static FLOOD: AtomicU64 = AtomicU64::new(0);
pub static STALL: AtomicU64 = AtomicU64::new(0);
/// Heartbeats that took the place of their mover's last, still waiting
/// for its map; and packets a client's session waited to send, its share
/// of the map's mailbox full (`[network] max_queued_packets`).
pub static COALESCED: AtomicU64 = AtomicU64::new(0);
pub static HELD_BACK: AtomicU64 = AtomicU64::new(0);

/// The maps' seconds, waiting for the writer.
static SAMPLES: Mutex<Vec<Sample>> = Mutex::new(Vec::new());

thread_local! {
    /// The update steps' times on this thread, since its map's sampler
    /// last took them: an update runs on one thread, its sampler right
    /// after it.
    static STEPS: std::cell::RefCell<Vec<(&'static str, Duration)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// An update step, `name`, took `took`.
pub fn step_done(name: &'static str, took: Duration) {
    STEPS.with(|s| s.borrow_mut().push((name, took)));
}

/// Whether the stats are being written.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A map's second.
#[derive(Debug, Default, Clone, serde::Serialize)]
struct Sample {
    map: u32,
    instance: u32,
    players: usize,
    awake: usize,
    mailbox: usize,
    updates_us: Vec<u32>,
    events: u64,
    events_us: u64,
    biggest_queue: usize,
    queued: usize,
    visibility_waiting: usize,
    /// Each update step's time over the second, by name.
    steps_us: std::collections::BTreeMap<&'static str, u64>,
    /// The map's broadcast window at the second's end, ms
    /// (`[network] broadcast_batch_*`), and the smoothed busy share that
    /// steers it.
    batch_ms: f64,
    batch_busy: f64,
    /// The server's smoothed CPU share, as the window last read it.
    batch_cpu: f64,
    /// Hyperspawn's pockets at a factor of 2 or more (`[hyperspawn]`).
    hot_pockets: usize,
}

/// What a map's actor keeps of its second, until it hands it over.
#[derive(Debug)]
pub struct Sampler {
    updates_us: Vec<u32>,
    steps_us: std::collections::BTreeMap<&'static str, u64>,
    events: u64,
    events_us: u64,
    visibility_waiting: usize,
    due: Instant,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            updates_us: Vec::with_capacity(24),
            steps_us: std::collections::BTreeMap::new(),
            events: 0,
            events_us: 0,
            visibility_waiting: 0,
            due: crate::clock::now() + Duration::from_secs(1),
        }
    }
}

fn micros(d: Duration) -> u32 {
    u32::try_from(d.as_micros()).unwrap_or(u32::MAX)
}

impl Sampler {
    /// `n` events, handled in a burst, took `took`.
    pub fn events(&mut self, n: u64, took: Duration) {
        self.events += n;
        self.events_us += took.as_micros() as u64;
    }

    /// After an update: its time, and once a second the map's second
    /// handed over, with `mailbox` events waiting.
    pub fn update(&mut self, map: &Map, mailbox: usize) {
        self.updates_us.push(micros(map.stats.last_update));
        self.visibility_waiting = self.visibility_waiting.max(map.visibility_dirty.len());
        STEPS.with(|steps| {
            for (name, took) in steps.borrow_mut().drain(..) {
                *self.steps_us.entry(name).or_default() += took.as_micros() as u64;
            }
        });
        if map.now < self.due {
            return;
        }
        self.due = map.now + Duration::from_secs(1);
        let (mut biggest, mut queued) = (0, 0);
        for p in map.players.values() {
            let q = p.outbound.queued_bytes();
            biggest = biggest.max(q);
            queued += q;
        }
        let MapKey { map: id, instance } = map.key;
        let sample = Sample {
            map: id,
            instance,
            players: map.players.len(),
            awake: map.awake.len(),
            mailbox,
            updates_us: std::mem::take(&mut self.updates_us),
            events: std::mem::take(&mut self.events),
            events_us: std::mem::take(&mut self.events_us),
            biggest_queue: biggest,
            queued,
            visibility_waiting: std::mem::take(&mut self.visibility_waiting),
            steps_us: std::mem::take(&mut self.steps_us),
            batch_ms: map.batch.window().as_secs_f64() * 1000.0,
            batch_busy: (map.batch.busy() * 1000.0).round() / 1000.0,
            batch_cpu: (map.batch.cpu() * 1000.0).round() / 1000.0,
            hot_pockets: crate::game::map::hyperspawn::hot_pockets(map),
        };
        SAMPLES.lock().push(sample);
    }
}

/// Start writing, if `WVS_STATS_FILE` names a file.
pub fn start(realm: &Arc<Realm>) {
    let Some(path) = std::env::var_os(VAR).filter(|p| !p.is_empty()) else {
        return;
    };
    let file = match std::fs::File::create(&path) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!("{VAR}: can't create {}: {e}", path.to_string_lossy());
            return;
        }
    };
    tracing::info!("stats: a line a second to {}", path.to_string_lossy());
    ON.store(true, Ordering::Relaxed);
    tokio::spawn(write(realm.clone(), std::io::BufWriter::new(file)));
}

async fn write(realm: Arc<Realm>, mut out: std::io::BufWriter<std::fs::File>) {
    let started = crate::clock::now();
    let mut ticker = crate::clock::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        let maps = std::mem::take(&mut *SAMPLES.lock());
        let line = serde_json::json!({
            "t": crate::clock::since(started).as_secs_f64(),
            "unix": crate::clock::system_now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64()),
            "online": realm.registry.online_count(),
            "packets_in": crate::game::conn::PACKETS_IN.load(Ordering::Relaxed),
            "packets_out": crate::game::conn::PACKETS_OUT.load(Ordering::Relaxed),
            "bytes_out": BYTES_OUT.load(Ordering::Relaxed),
            "heartbeats_coalesced": COALESCED.load(Ordering::Relaxed),
            "packets_held_back": HELD_BACK.load(Ordering::Relaxed),
            "disconnects": {
                "budget": BUDGET.load(Ordering::Relaxed),
                "flood": FLOOD.load(Ordering::Relaxed),
                "stall": STALL.load(Ordering::Relaxed),
            },
            "memory_guard": {
                "on": crate::game::memory_guard::on(),
                "engaged": crate::game::memory_guard::ENGAGED.load(Ordering::Relaxed),
            },
            "cpu_secs": cpu_secs(),
            "rss_kb": rss_kb(),
            "maps": maps,
        });
        let wrote = writeln!(out, "{line}").and_then(|()| out.flush());
        if let Err(e) = wrote {
            tracing::warn!("stats: can't write: {e}; stopping");
            ON.store(false, Ordering::Relaxed);
            return;
        }
    }
}

/// The process's user and system time in seconds, since it started; null
/// in the stats file where [`cpu_time`] has none.
fn cpu_secs() -> Option<f64> {
    cpu_time().map(|d| d.as_secs_f64())
}

/// The process's user and system time, since it started: the stats file's
/// `cpu_secs`, and what steers the maps' broadcast windows
/// (`map::batch::start_cpu`). None when the system won't say.
#[cfg(unix)]
pub(crate) fn cpu_time() -> Option<Duration> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: getrusage fills the struct it is given.
    let r = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if r != 0 {
        return None;
    }
    // SAFETY: filled, as it returned 0.
    let u = unsafe { usage.assume_init() };
    let d = |t: libc::timeval| {
        Duration::from_secs(t.tv_sec.max(0) as u64) + Duration::from_micros(t.tv_usec.max(0) as u64)
    };
    Some(d(u.ru_utime) + d(u.ru_stime))
}

/// On Windows, its kernel and user times (`GetProcessTimes`), each a
/// FILETIME: a count of 100 ns.
#[cfg(windows)]
pub(crate) fn cpu_time() -> Option<Duration> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: four FILETIMEs for GetProcessTimes to write; the current
    // process's handle needs no closing.
    let ok = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    } != 0;
    let count = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ok.then(|| Duration::from_nanos(count(kernel).saturating_add(count(user)).saturating_mul(100)))
}

/// Neither Unix nor Windows: no CPU time (the stats file's `cpu_secs` is
/// null, and the maps' windows go by their own load alone).
#[cfg(not(any(unix, windows)))]
pub(crate) fn cpu_time() -> Option<Duration> {
    None
}

/// The process's resident set: on Windows, its working set.
#[cfg(windows)]
pub(crate) fn rss_kb() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: a zeroed PROCESS_MEMORY_COUNTERS of `size` bytes, written by
    // GetProcessMemoryInfo; the current process's handle needs no closing.
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = size;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) } != 0;
    ok.then_some(counters.WorkingSetSize as u64 / 1024)
}

/// The process's resident set, from `/proc/self/status`.
#[cfg(not(windows))]
pub(crate) fn rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_reads() {
        if cfg!(any(unix, windows)) {
            assert!(cpu_secs().is_some());
        }
        if cfg!(any(target_os = "linux", windows)) {
            assert!(rss_kb().is_some_and(|kb| kb > 0));
        }
    }

    /// The process's user and system time as `/proc/self/stat` has it, in
    /// clock ticks: what `cpu_secs` read before [`cpu_time`].
    #[cfg(target_os = "linux")]
    fn proc_cpu_time() -> Duration {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap();
        let rest = &stat[stat.rfind(')').unwrap() + 2..];
        let mut fields = rest.split_whitespace();
        let utime: f64 = fields.nth(11).unwrap().parse().unwrap();
        let stime: f64 = fields.next().unwrap().parse().unwrap();
        // SAFETY: sysconf reads a constant.
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        assert!(ticks > 0);
        Duration::from_secs_f64((utime + stime) / ticks as f64)
    }

    /// A tenth of a second of work shows in the CPU time, which never goes
    /// back, is no more than the machine could have given, and on Linux is
    /// what `/proc` says.
    #[cfg(any(unix, windows))]
    #[test]
    fn the_cpu_time_counts_the_work_done() {
        let burn = Duration::from_millis(100);
        let began = std::time::Instant::now();
        let first = cpu_time().unwrap();
        let mut last = first;
        let mut x = 0u64;
        while last - first < burn {
            for i in 0..200_000u64 {
                x = x.wrapping_mul(31).wrapping_add(i);
            }
            std::hint::black_box(x);
            let now = cpu_time().unwrap();
            assert!(now >= last, "{now:?} after {last:?}");
            last = now;
            assert!(
                began.elapsed() < Duration::from_secs(30),
                "{:?} of CPU in 30 s of work",
                last - first
            );
        }
        // Every core at once is the most a process gets.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
        let most = began.elapsed() * cores + Duration::from_millis(50);
        assert!(last - first <= most, "{:?} of CPU in {:?}", last - first, began.elapsed());
        // As `cpu_secs` gives it.
        let secs = cpu_secs().unwrap();
        assert!(secs >= last.as_secs_f64(), "{secs} after {last:?}");

        #[cfg(target_os = "linux")]
        {
            // The kernel's two readings of the same clock, a tick (10 ms)
            // coarse in `/proc` and taken a moment apart.
            let (ours, procs) = (cpu_time().unwrap(), proc_cpu_time());
            let apart = ours.abs_diff(procs);
            assert!(apart <= Duration::from_millis(40), "{ours:?} against /proc's {procs:?}");
        }
    }

    #[test]
    fn a_sample_is_one_json_object() {
        let s = Sample {
            map: 1,
            updates_us: vec![1200, 900],
            ..Default::default()
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["map"], 1);
        assert_eq!(v["updates_us"][1], 900);
    }
}
