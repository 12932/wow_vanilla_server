//! The server's start, for both binaries: the logs, the config, the data
//! setup (offered, or run as `wvs-setup`), the accounts, then the login
//! server and the world.

use std::sync::{Arc, Mutex};

use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use crate::setup;

/// What the process is for.
pub enum Start {
    /// The server, offering the setup if the navmesh or terrain is missing.
    Server,
    /// `wvs-setup`: the setup, then the server if the player wants it.
    /// `fake` builds nothing, into a temporary folder.
    Setup { opts: setup::Options, fake: bool },
}

/// Run until shut down; returns the process's exit code.
pub fn main(start: Start) -> u8 {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(8);
    // The world runs on tokio, a task per map and per connection.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(cores)
        .enable_all()
        .build()
        .expect("tokio runtime");
    runtime.block_on(async_main(start))
}

async fn async_main(start: Start) -> u8 {
    // Tracy only with `WOW_TRACY=1`: without it the profiler stays dormant
    // and opens no port (docs/PROFILING.md).
    crate::tracy::start_from_env();
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(false)
                // Past the setup's progress bars while they are drawn.
                .with_writer(setup::ui::LogWriter)
                // Recast's complaints, by the thousand in a navmesh build,
                // and a line an archive each time the client is opened.
                .with_filter(log_filter("info,landmark=off,wow_mpq=warn")),
        )
        .with(crate::tracy::messages())
        .init();
    // Panics in the log, with where they happened, once.
    crate::game::supervisor::install_panic_hook();

    let mut cfg = match crate::config::load(std::path::Path::new(crate::config::PATH)) {
        Ok(cfg) => cfg,
        Err(e) => {
            tracing::error!("{e}");
            return 2;
        }
    };
    match start {
        Start::Server => {
            if !tokio::task::block_in_place(|| setup::at_startup(&mut cfg.world)) {
                return 0;
            }
        }
        Start::Setup { opts, fake } => {
            if let Some(code) = tokio::task::block_in_place(|| run_setup(&opts, fake, &cfg.world)) {
                return code;
            }
            cfg.world.default_dirs();
        }
    }
    crate::config::install(cfg);
    let cfg = crate::config::config();
    crate::priority::apply(cfg.server.nice);
    // Before anything touches the store: one server a store, and the
    // world's port ours. A second server (the next process started before
    // the last has gone) stops here, not after it has migrated the store
    // and swept the realm's records on its own copy of them.
    let _lock = match crate::game::store::lock(&cfg.world.characters_db) {
        Ok(lock) => lock,
        Err(e) => {
            tracing::error!("{e}");
            return 2;
        }
    };
    let world = match listen_for_world(cfg.network.world_address.as_str()).await {
        Ok(listener) => listener,
        Err((line, code)) => {
            tracing::error!("{line}");
            return code;
        }
    };
    match crate::accounts::Accounts::open(
        &cfg.world.characters_db,
        cfg.accounts.creation,
        cfg.accounts.everyone_gm,
        cfg.accounts.gm.clone().into_iter().collect(),
    ) {
        Ok(a) => crate::accounts::install(a),
        Err(e) => {
            tracing::error!(
                "can't open the accounts in {}: {e}",
                cfg.world.characters_db.display()
            );
            return 2;
        }
    }

    let users: crate::auth::UserCache = Arc::new(Mutex::new(crate::auth::UserCacheInner::new()));
    let auth_server = {
        let users = users.clone();
        tokio::spawn(crate::game::supervisor::supervise(
            "the login server",
            move || crate::auth::auth(users.clone()),
        ))
    };
    // The world returns once it has saved everyone after a shutdown signal.
    let code = crate::game::run(users, world).await;
    auth_server.abort();
    code
}

/// The log's word for a listener's address in use, in the line that says it
/// can't listen: the same on every OS and in every language, as the OS's
/// own text ("Address already in use", "Only one usage of each socket
/// address...") is neither. What starts the server (peon) reads it.
pub const ADDR_IN_USE_MARK: &str = "addr-in-use";

/// The exit code of a server whose world address was in use (Linux's
/// `EADDRINUSE`, on every OS); 2 for any other start that can't go on.
pub const ADDR_IN_USE_EXIT: u8 = 98;

/// Why a listener didn't bind: its address in use, or anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindFailure {
    AddrInUse,
    Other,
}

impl BindFailure {
    /// By the error's kind, never its text.
    pub fn of(e: &std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::AddrInUse => Self::AddrInUse,
            _ => Self::Other,
        }
    }

    /// The error as the log has it: the OS's text, after
    /// [`ADDR_IN_USE_MARK`] for an address in use.
    pub fn text(e: &std::io::Error) -> String {
        match Self::of(e) {
            Self::AddrInUse => format!("{ADDR_IN_USE_MARK}: {e}"),
            Self::Other => e.to_string(),
        }
    }

    /// The exit code of a server whose world listener didn't bind.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::AddrInUse => ADDR_IN_USE_EXIT,
            Self::Other => 2,
        }
    }
}

/// Bind the world's listener; failing, the log's line and the exit code.
async fn listen_for_world(address: &str) -> Result<tokio::net::TcpListener, (String, u8)> {
    tokio::net::TcpListener::bind(address).await.map_err(|e| {
        (
            format!("can't listen for the world on {address}: {}", BindFailure::text(&e)),
            BindFailure::of(&e).exit_code(),
        )
    })
}

/// The log's filter: `RUST_LOG` if it is set and reads, else `default`.
/// Its syntax is `Targets`': a comma-separated list of `target=level` and
/// at most one bare `level`, the default (`trace`, `debug`, `info`, `warn`,
/// `error` or `off`); a target is a module path's prefix
/// (`wow_vanilla_server::game::map=debug`). No span or field filters.
pub fn log_filter(default: &str) -> Targets {
    filter_from(std::env::var("RUST_LOG").ok().as_deref(), default)
}

fn filter_from(rust_log: Option<&str>, default: &str) -> Targets {
    let default = || default.parse().expect("the default log filter reads");
    match rust_log {
        Some(s) if !s.trim().is_empty() => s.parse().unwrap_or_else(|e| {
            eprintln!("RUST_LOG={s:?} doesn't read ({e}): the default filter instead");
            default()
        }),
        _ => default(),
    }
}

/// `--print-config`: the effective config (or with `defaults`, the
/// reference) on stdout, as commented TOML; what was clamped on stderr.
pub fn print_config(defaults: bool) -> u8 {
    if defaults {
        print!("{}", crate::config::reference());
        return 0;
    }
    match crate::config::load_full(std::path::Path::new(crate::config::PATH)) {
        Ok(loaded) => {
            for w in &loaded.warnings {
                eprintln!("warning: {w}");
            }
            print!(
                "{}",
                crate::config::render(
                    &loaded.config,
                    "wow_vanilla_server's effective settings: the defaults, config.toml over them,\n\
                     and WVS__SECTION__KEY environment variables over that.\n\
                     \n\
                     Generated by `wow_vanilla_server --print-config`. See docs/CONFIG.md."
                )
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

/// `wvs-setup`: `None` to go on and start the server, else the exit code.
fn run_setup(opts: &setup::Options, fake: bool, world: &crate::config::WorldConfig) -> Option<u8> {
    if !opts.yes && !setup::terminal() {
        eprintln!(
            "wvs-setup: there is no terminal to ask on. In a script, give it --yes, with --client \
             <folder> and --maps all|azeroth|<names>."
        );
        return Some(2);
    }
    let (dirs, builder): (setup::Dirs, Box<dyn setup::Builder>) = if fake {
        let tmp = std::env::temp_dir().join("wvs-setup-fake");
        eprintln!("Building nothing (--fake), into {}.", tmp.display());
        let fake = setup::Fake {
            delay: std::time::Duration::from_millis(3),
            ..Default::default()
        };
        let dirs = setup::Dirs {
            nav: tmp.join("nav"),
            terrain: tmp.join("terrain"),
        };
        (dirs, Box::new(fake))
    } else {
        (setup::Dirs::of(world), Box::new(setup::Rustigator))
    };
    match setup::run(opts, &dirs, builder.as_ref()) {
        Ok(setup::Outcome::Built) if !opts.yes && !fake => {
            match setup::ui::confirm("Start the server now?", true) {
                Some(true) => None,
                _ => Some(0),
            }
        }
        Ok(setup::Outcome::Built) => {
            if !fake {
                eprintln!("Start the server with `cargo run --release`.");
            }
            Some(0)
        }
        Ok(setup::Outcome::Declined) => Some(0),
        Ok(setup::Outcome::Stopped) => Some(130),
        Err(e) => {
            eprintln!("wvs-setup: {e}.");
            Some(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ADDR_IN_USE_EXIT, ADDR_IN_USE_MARK, BindFailure, filter_from, listen_for_world};
    use tracing::Level;

    const DEFAULT: &str = "info,landmark=off,wow_mpq=warn";

    /// A world address someone else is listening on: the line names it
    /// with the marker, and the exit code is the one for it.
    #[tokio::test]
    async fn a_world_port_in_use_is_marked_and_exits_98() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = held.local_addr().unwrap().to_string();
        let (line, code) = listen_for_world(&address).await.unwrap_err();
        assert_eq!(code, 98);
        assert_eq!(code, ADDR_IN_USE_EXIT);
        assert!(
            line.starts_with(&format!(
                "can't listen for the world on {address}: {ADDR_IN_USE_MARK}: "
            )),
            "{line}"
        );
        assert!(line.contains("addr-in-use"), "{line}");
        // One nobody has, it gets.
        let world = listen_for_world("127.0.0.1:0").await.unwrap();
        assert!(world.local_addr().unwrap().ip().is_loopback());
    }

    /// A bind's failure is told by its kind, whatever its text; any other
    /// than an address in use reads and exits as before.
    #[test]
    fn a_bind_failure_is_told_by_its_kind() {
        use std::io::{Error, ErrorKind};
        // Windows' text for it, with no word of Linux's.
        let taken = Error::new(
            ErrorKind::AddrInUse,
            "Only one usage of each socket address is normally permitted.",
        );
        assert_eq!(BindFailure::of(&taken), BindFailure::AddrInUse);
        assert_eq!(BindFailure::of(&taken).exit_code(), 98);
        assert_eq!(
            BindFailure::text(&taken),
            "addr-in-use: Only one usage of each socket address is normally permitted."
        );
        for kind in [
            ErrorKind::PermissionDenied,
            ErrorKind::AddrNotAvailable,
            ErrorKind::InvalidInput,
        ] {
            // Its text naming an address in use doesn't make it one.
            let e = Error::new(kind, "Address already in use");
            assert_eq!(BindFailure::of(&e), BindFailure::Other, "{kind:?}");
            assert_eq!(BindFailure::of(&e).exit_code(), 2, "{kind:?}");
            assert_eq!(BindFailure::text(&e), "Address already in use", "{kind:?}");
        }
    }

    /// Without `RUST_LOG`, the server's default: `info`, Recast's
    /// `landmark` off and the archives' `wow_mpq` at `warn`.
    #[test]
    fn the_default_log_filter_is_info_without_landmark_and_with_wow_mpqs_warnings() {
        for unset in [None, Some(""), Some("  ")] {
            let f = filter_from(unset, DEFAULT);
            assert!(f.would_enable("wow_vanilla_server::game::map", &Level::INFO));
            assert!(!f.would_enable("wow_vanilla_server::game::map", &Level::DEBUG));
            assert!(!f.would_enable("landmark", &Level::ERROR));
            assert!(f.would_enable("wow_mpq::archive", &Level::WARN));
            assert!(!f.would_enable("wow_mpq::archive", &Level::INFO));
        }
    }

    /// `RUST_LOG` takes a bare default level and `target=level`s, a target
    /// being a module path's prefix; what doesn't read leaves the default.
    #[test]
    fn rust_log_takes_a_level_and_target_levels_and_what_doesnt_read_is_the_default() {
        let f = filter_from(Some("warn,wow_vanilla_server::game::map=debug"), DEFAULT);
        assert!(f.would_enable("wow_vanilla_server::game::map::ai", &Level::DEBUG));
        assert!(!f.would_enable("wow_vanilla_server::game::session", &Level::INFO));
        assert!(f.would_enable("wow_vanilla_server::game::session", &Level::WARN));
        let f = filter_from(Some("debug"), DEFAULT);
        assert!(
            f.would_enable("landmark", &Level::DEBUG),
            "a bare level is all"
        );
        let f = filter_from(Some("off"), DEFAULT);
        assert!(!f.would_enable("wow_vanilla_server", &Level::ERROR));
        // A span filter is env-filter's, not Targets': its brackets are part
        // of a target no module has.
        let f = filter_from(Some("wow_vanilla_server[login]=debug"), DEFAULT);
        assert!(!f.would_enable("wow_vanilla_server", &Level::ERROR));
        // A level that isn't one doesn't read: the default instead.
        let f = filter_from(Some("wow_vanilla_server=loud"), DEFAULT);
        assert!(f.would_enable("wow_vanilla_server", &Level::INFO));
        assert!(!f.would_enable("wow_vanilla_server", &Level::DEBUG));
        assert!(!f.would_enable("landmark", &Level::ERROR));
    }
}
