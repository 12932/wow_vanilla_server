//! The world's clock: real time, or real time sped up (`WVS_SPEED`), so a
//! test run of bots plays an hour of the world in minutes.
//!
//! Every time the world goes by is read here ([`now`], [`system_now`],
//! [`since`]), and every wait is a wait of the world's time ([`sleep`],
//! [`sleep_until`], [`interval`], [`timeout`]): at a speed of 10 a respawn
//! of five minutes comes in thirty seconds, a fifty-millisecond update
//! every five, and a cast, a swing, a regeneration's tick all keep their
//! shares of it. At a speed of 1 (the default) it is the machine's clock,
//! as it ever was.
//!
//! A program and those it talks to (the bots, their worker) must run at
//! the one speed: they time each other (a movement's timestamp, a ping).

use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime};

/// The environment variable the speed is read from, once, at the first
/// look at the clock: a number, 1 or more.
pub const SPEED_VAR: &str = "WVS_SPEED";

/// The most the world is sped up. At 100 an update is due every half a real
/// millisecond: forty bots' continent takes a quarter of one (its median),
/// and the server fills a core of its own (at 50, 0.8 of one). Past this,
/// an update's work no longer fits its share of a real second.
pub const MOST_SPEED: f64 = 100.0;

struct Clock {
    speed: f64,
    /// The machine's clocks when the world's began: the world's runs from
    /// them, `speed` times as fast.
    real: Instant,
    system: SystemTime,
}

static CLOCK: OnceLock<Clock> = OnceLock::new();

fn clock() -> &'static Clock {
    CLOCK.get_or_init(|| {
        fine_timer();
        Clock {
            speed: parse(std::env::var(SPEED_VAR).ok().as_deref()),
            real: Instant::now(),
            system: SystemTime::now(),
        }
    })
}

/// Windows' timers tick every 15.6 ms unless a process asks for finer:
/// the world's 50 ms update came 16 times a second, not 20, and at a speed
/// of 10 (an update every 5 real ms) 7. The process holds 1 ms for its
/// life, as a game client does (the tests' harness asks the same).
fn fine_timer() {
    #[cfg(windows)]
    // SAFETY: timeBeginPeriod takes a plain integer; the period is held
    // for the life of the process.
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
}

/// The speed `value` says: 1 if none, or not a number of 1 to
/// [`MOST_SPEED`].
pub fn parse(value: Option<&str>) -> f64 {
    value
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && (1.0..=MOST_SPEED).contains(s))
        .unwrap_or(1.0)
}

/// How many times faster than real time the world goes.
pub fn speed() -> f64 {
    clock().speed
}

/// Whether the world goes at real time.
fn real_time() -> bool {
    speed() == 1.0
}

/// The world's now.
pub fn now() -> Instant {
    let c = clock();
    if c.speed == 1.0 {
        return Instant::now();
    }
    c.real + c.real.elapsed().mul_f64(c.speed)
}

/// The world's now, as a time of day (an auction's end, a mail's).
pub fn system_now() -> SystemTime {
    let c = clock();
    if c.speed == 1.0 {
        return SystemTime::now();
    }
    c.system + c.real.elapsed().mul_f64(c.speed)
}

/// The machine's time of day when the world's is `at` (a [`system_now`]
/// to come): what a client is told, whose clock is the machine's. `at`
/// itself at real time, and for a time before the world began.
pub fn real_time_of(at: SystemTime) -> SystemTime {
    let c = clock();
    match at.duration_since(c.system) {
        Ok(since) if c.speed != 1.0 => c.system + since.div_f64(c.speed),
        _ => at,
    }
}

/// A test's world at `speed`, asked for before its first look at the
/// clock (under nextest a test is a process, so its clock is its own).
/// Whether the world goes at it.
#[cfg(test)]
pub fn start_at(speed: f64) -> bool {
    fine_timer();
    let _ = CLOCK.set(Clock {
        speed,
        real: Instant::now(),
        system: SystemTime::now(),
    });
    self::speed() == speed
}

/// The world's time since `at` (an [`Instant`] of [`now`]'s): what
/// `at.elapsed()` is at real time.
pub fn since(at: Instant) -> Duration {
    now().saturating_duration_since(at)
}

/// The real time `d` of the world's takes.
pub fn real(d: Duration) -> Duration {
    if real_time() { d } else { d.div_f64(speed()) }
}

/// Waits `d` of the world's time.
pub async fn sleep(d: Duration) {
    tokio::time::sleep(real(d)).await;
}

/// Waits until the world's `at`.
pub async fn sleep_until(at: Instant) {
    sleep(at.saturating_duration_since(now())).await;
}

/// A ticker every `every` of the world's time.
pub fn interval(every: Duration) -> tokio::time::Interval {
    tokio::time::interval(real(every))
}

/// `f`, given `d` of the world's time to finish.
pub async fn timeout<F: std::future::Future>(
    d: Duration,
    f: F,
) -> Result<F::Output, tokio::time::error::Elapsed> {
    tokio::time::timeout(real(d), f).await
}

/// `f`, given until the world's `at` to finish.
pub async fn timeout_at<F: std::future::Future>(
    at: Instant,
    f: F,
) -> Result<F::Output, tokio::time::error::Elapsed> {
    timeout(at.saturating_duration_since(now()), f).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_is_a_number_of_one_to_the_most() {
        assert_eq!(parse(None), 1.0);
        assert_eq!(parse(Some("10")), 10.0);
        assert_eq!(parse(Some(" 2.5 ")), 2.5);
        assert_eq!(parse(Some("100")), MOST_SPEED);
        for bad in ["0.5", "0", "-3", "fast", "NaN", "inf", "101"] {
            assert_eq!(parse(Some(bad)), 1.0, "{bad}");
        }
    }

    /// The tests' world goes at real time: its clock is the machine's.
    #[test]
    fn at_real_time_the_clock_is_the_machines() {
        assert_eq!(speed(), 1.0);
        let (a, b, c) = (Instant::now(), now(), Instant::now());
        assert!(a <= b && b <= c);
        assert_eq!(real(Duration::from_secs(3)), Duration::from_secs(3));
    }
}
