//! What each operating system does its own way. Places are in the units the
//! desktop itself uses: points on macOS, pixels on Windows and Linux.

use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};
#[cfg(any(target_os = "macos", windows, test))]
use std::{
    sync::atomic::AtomicU64,
    time::{Duration, Instant},
};

/// Wakes the event loop when the pointer moves or a button changes, so a
/// resting pet reacts at once instead of waiting for the next scheduled frame.
type Waker = Box<dyn Fn() + Send + Sync>;

static WAKER: OnceLock<Waker> = OnceLock::new();
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);
#[cfg(any(target_os = "macos", windows, test))]
static WAKE_CLOCK: OnceLock<Instant> = OnceLock::new();
#[cfg(any(target_os = "macos", windows, test))]
static LAST_WAKE: AtomicU64 = AtomicU64::new(0);

/// Wakes arrive at most this often; the scheduled frames still pace the pet.
/// One display frame is enough to start tracking at once without spinning the
/// loop faster than the screen can show.
#[cfg(any(target_os = "macos", windows, test))]
const WAKE_INTERVAL: Duration = Duration::from_millis(16);

/// Gives the platform a way to wake the event loop early.
pub fn set_waker(waker: impl Fn() + Send + Sync + 'static) {
    let _ = WAKER.set(Box::new(waker));
}

/// Asks for an early frame. Signals can come in bursts (high polling-rate mice
/// report at 1 kHz), so they are coalesced and rate-limited.
#[cfg(any(target_os = "macos", windows, test))]
pub(crate) fn wake() {
    let Some(waker) = WAKER.get() else { return };
    if WAKE_PENDING.load(Ordering::Acquire) {
        return;
    }
    // 0 means "never"; shifting by one keeps the first signal from looking recent.
    let now = WAKE_CLOCK.get_or_init(Instant::now).elapsed().as_nanos() as u64 + 1;
    let last = LAST_WAKE.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < WAKE_INTERVAL.as_nanos() as u64 {
        return;
    }
    if WAKE_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    LAST_WAKE.store(now, Ordering::Relaxed);
    waker();
}

/// Marks the wake as handled at the start of an active frame, so the next
/// pointer signal can wake the loop again.
pub fn clear_wake() {
    WAKE_PENDING.store(false, Ordering::Release);
}

/// What the mouse and the system are up to, besides where the pointer is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Signals {
    /// Left, right, middle.
    pub buttons: [bool; 3],
    /// Signed scroll wheel delta in web-like pixels since the last read:
    /// positive scrolls down the page (forward roll), negative scrolls up (backward roll).
    pub scroll: f32,
    pub loading: bool,
    pub volume: Option<cat_cursor::volume::Volume>,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
compile_error!("the cat lives on Windows, macOS, and Linux only");

/// Single-instance protection is Windows-only; other platforms allow another copy.
#[cfg(not(windows))]
pub fn single_instance() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn wakes_coalesce_and_rate_limit() {
        let count = Arc::new(AtomicU64::new(0));
        let seen = Arc::clone(&count);
        set_waker(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        clear_wake();
        LAST_WAKE.store(0, Ordering::Relaxed);
        wake();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        wake();
        assert_eq!(count.load(Ordering::SeqCst), 1, "a pending wake must not send again");
        clear_wake();
        LAST_WAKE.store(u64::MAX, Ordering::Relaxed);
        wake();
        assert_eq!(count.load(Ordering::SeqCst), 1, "wakes must be rate limited");
        LAST_WAKE.store(0, Ordering::Relaxed);
        wake();
        assert_eq!(count.load(Ordering::SeqCst), 2, "a later wake gets through again");
    }
}
