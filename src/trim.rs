//! Port of Trim.swift: memory the app has finished with, handed back to the system.
//!
//! Upstream reads the footprint (one kernel call) when the app goes to the
//! background or an extension's rules have been built, and when it has grown
//! by a good margin since the last look, asks malloc to give back what it is
//! holding empty. Nothing runs on a timer. On Linux the footprint is the
//! resident set from /proc/self/statm and the relief is glibc's malloc_trim;
//! the work runs off the main thread as upstream's utility queue does.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Growth worth a walk. Below this, what comes back isn't worth noticing.
const MARGIN: u64 = 64 << 20;
/// Read and written by the one look running at a time.
static AFTER: AtomicU64 = AtomicU64::new(0);
static QUEUE: Mutex<()> = Mutex::new(());

unsafe extern "C" {
    fn malloc_trim(pad: usize) -> i32;
    fn sysconf(name: i32) -> i64;
}
const SC_PAGESIZE: i32 = 30;

/// Started once, at launch: the background is one moment to look.
pub fn start(window: &gtk::ApplicationWindow) {
    use gtk::prelude::*;
    window.connect_is_active_notify(|w| {
        if !w.is_active() {
            look();
        }
    });
}

/// An extension's rules were just built; what building them took can go.
/// A moment later, for the last of the work WebKit does after answering.
#[allow(dead_code)]
pub fn rules_built() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(2));
        look_now();
    });
}

fn look() {
    std::thread::spawn(look_now);
}

fn look_now() {
    let _one = QUEUE.lock();
    if !worth(footprint(), AFTER.load(Ordering::Relaxed)) {
        return;
    }
    unsafe { malloc_trim(0) };
    AFTER.store(footprint(), Ordering::Relaxed);
}

fn worth(now: u64, after: u64) -> bool {
    now > after + MARGIN
}

/// What the system monitor calls Memory for this process: its resident set.
pub fn footprint() -> u64 {
    let Ok(statm) = std::fs::read_to_string("/proc/self/statm") else {
        return 0;
    };
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    pages * unsafe { sysconf(SC_PAGESIZE) }.max(0) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_only_past_the_margin() {
        assert!(!worth(10 << 20, 0));
        assert!(worth(65 << 20, 0));
        assert!(!worth(100 << 20, 60 << 20));
    }

    #[test]
    fn the_footprint_is_read() {
        assert!(footprint() > 0);
    }
}
