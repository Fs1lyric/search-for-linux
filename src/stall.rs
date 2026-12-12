//! Not upstream: a watch on the main thread, for this port alone.
//!
//! Hyprland asks "Application Not Responding" when the window doesn't
//! answer its ping for a few seconds, which means something held the GTK
//! thread. A beat is set on that thread twenty times a second; a thread of
//! its own looks at it, and when it has been quiet for two seconds it
//! writes every thread's stack (`eu-stack`, from elfutils) to
//! `~/.local/state/search-for-linux/stalls.log`, once per stall. The log
//! names what held it.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static BEAT: AtomicU64 = AtomicU64::new(0);

/// Quiet this long, in milliseconds, is a stall worth writing down.
const STALL_MS: u64 = 2000;
/// The log is started again past this size.
const LOG_MAX: u64 = 2 * 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Whether a gap since the last beat is a stall, and whether one already
/// written is over (so the next is written too).
pub fn judge(gap_ms: u64, written: bool) -> (bool, bool) {
    judge_at(gap_ms, written, STALL_MS)
}

/// `judge` against another threshold: probes set `SEARCH_STALL_MS` lower
/// to catch the short holds that make the window feel heavy.
pub fn judge_at(gap_ms: u64, written: bool, stall_ms: u64) -> (bool, bool) {
    if gap_ms >= stall_ms {
        (!written, true)
    } else if gap_ms < stall_ms / 2 {
        (false, false)
    } else {
        (false, written)
    }
}

pub fn log_path() -> std::path::PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join(".local/state")
        });
    base.join("search-for-linux/stalls.log")
}

/// Starts the beat and the watch. Not in test runs.
pub fn start() {
    if crate::store::testing() && std::env::var_os("SEARCH_STALL").is_none() {
        return;
    }
    BEAT.store(now_ms(), Ordering::Relaxed);
    gtk::glib::timeout_add_local(Duration::from_millis(50), || {
        BEAT.store(now_ms(), Ordering::Relaxed);
        gtk::glib::ControlFlow::Continue
    });
    let _ = std::thread::Builder::new()
        .name("stall-watch".into())
        .spawn(|| {
            let stall_ms = std::env::var("SEARCH_STALL_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(STALL_MS);
            let look = Duration::from_millis((stall_ms / 4).clamp(50, 500));
            let mut written = false;
            loop {
                std::thread::sleep(look);
                let gap = now_ms().saturating_sub(BEAT.load(Ordering::Relaxed));
                let (write, still) = judge_at(gap, written, stall_ms);
                if write {
                    dump(gap);
                }
                written = still;
            }
        });
}

fn dump(gap: u64) {
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::remove_file(&path);
    }
    let Ok(mut log) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    let when = gtk::glib::DateTime::now_local()
        .ok()
        .and_then(|d| d.format("%F %T").ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let _ = writeln!(log, "\n=== {when}: main thread quiet {gap} ms ===");
    // ptrace is kept to children (yama scope 1): eu-stack, a child, may
    // look at this process only while it writes, then the door shuts.
    unsafe {
        libc::prctl(libc::PR_SET_PTRACER, libc::PR_SET_PTRACER_ANY, 0, 0, 0);
    }
    let out = std::process::Command::new("eu-stack")
        .args(["-p", &std::process::id().to_string()])
        // No debug info fetched over the network for each library: that
        // takes minutes, and the names in the symbol tables are enough.
        .env_remove("DEBUGINFOD_URLS")
        .output();
    unsafe {
        libc::prctl(libc::PR_SET_PTRACER, 0, 0, 0, 0);
    }
    match out {
        Ok(o) => {
            let _ = log.write_all(&o.stdout);
            let _ = log.write_all(&o.stderr);
        }
        Err(e) => {
            let _ = writeln!(log, "eu-stack couldn't run: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stall_is_written_once_until_it_is_over() {
        assert_eq!(judge(100, false), (false, false), "beating");
        assert_eq!(judge(2500, false), (true, true), "quiet: written");
        assert_eq!(
            judge(4000, true),
            (false, true),
            "the same stall, not again"
        );
        assert_eq!(judge(1500, true), (false, true), "not over yet");
        assert_eq!(judge(200, true), (false, false), "over");
        assert_eq!(judge(2100, false), (true, true), "the next one is written");
    }
}
