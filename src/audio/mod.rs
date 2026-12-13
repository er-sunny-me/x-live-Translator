pub mod devices;
pub mod echo;
pub mod input;
pub mod monitor;
pub mod output;
pub mod resample;
pub mod virtual_driver_manager;
pub mod virtual_output;
pub mod wasapi_loopback;

use std::sync::{
    atomic::{AtomicU64, Ordering},
    OnceLock,
};
use std::time::Instant;

// Keep clocks separate. Sending to Discord should not mute incoming system audio.
static LAST_VIRTUAL: AtomicU64 = AtomicU64::new(0);
static LAST_PLAYED: AtomicU64 = AtomicU64::new(0);
fn clock_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    1 + START.get_or_init(Instant::now).elapsed().as_millis() as u64
}
fn record_last_played() {
    LAST_PLAYED.fetch_max(clock_ms(), Ordering::Relaxed);
}

fn record_virtual_playback() {
    LAST_VIRTUAL.fetch_max(clock_ms(), Ordering::Relaxed);
}

fn playback_recent(tail_ms: u64) -> bool {
    let last = LAST_PLAYED.load(Ordering::Relaxed);
    last != 0 && clock_ms().saturating_sub(last) < tail_ms
}

pub fn protecting_mic() -> bool {
    // Allow time for the OS render buffer, acoustic reflections and capture latency.
    let last = LAST_VIRTUAL.load(Ordering::Relaxed);
    playback_recent(320) || virtual_guard(last, clock_ms())
}

fn virtual_guard(last: u64, now: u64) -> bool {
    // Include the virtual driver's queue, Discord monitoring and the room tail.
    last != 0 && now.saturating_sub(last) < 650
}

#[test]
fn virtual_guard_covers_playback_and_delayed_return() {
    assert!(!virtual_guard(0, 100));
    assert!(virtual_guard(100, 100));
    assert!(virtual_guard(100, 749));
    assert!(!virtual_guard(100, 750));
}
