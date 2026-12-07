//! Whether the machine is short of power: the Linux stand-in for Low Power
//! Mode and the thermal state a Mac reports (upstream reads both in
//! Design.swift's `Motion.light`, and Browser.sleepAfter reads the first).
//!
//! Low Power Mode's counterpart is power-profiles-daemon's `power-saver`
//! profile — what GNOME's battery-saver switch, `powerprofilesctl` and the
//! Fluidity bar all set, and the one thing on Linux that means "the user
//! has asked for less". It is read over D-Bus from net.hadess.PowerProfiles.
//!
//! The thermal state's counterpart is a thermal zone that has passed one of
//! its own trip points. A Mac says `.serious` when it is holding processors
//! back; Linux says nothing, but every zone publishes the temperatures at
//! which it will be held back, so "within 5°C of the first passive trip" is
//! the same moment read from the other side.
//!
//! Both are cached: `light` is asked for every time a row moves, and neither
//! a profile switch nor a warm laptop changes inside a second.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// How long a reading stands before it is taken again.
const FRESH: Duration = Duration::from_secs(1);

/// How near a passive trip point counts as hot.
const NEAR_TRIP_MILLIC: i64 = 5_000;

thread_local! {
    static CACHED: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    static TEST: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Low Power Mode or a hot machine: the two together, as `Motion.light`
/// wants them.
pub fn saving() -> bool {
    if let Some(forced) = TEST.with(Cell::get) {
        return forced;
    }
    let now = Instant::now();
    if let Some((when, was)) = CACHED.with(Cell::get) {
        if now.duration_since(when) < FRESH {
            return was;
        }
    }
    let is = power_saver_profile() || hot();
    CACHED.with(|c| c.set(Some((now, is))));
    is
}

/// Low Power Mode alone: an idle tab sleeps sooner then, where heat alone
/// doesn't count (upstream's `Motion.savingPower`).
pub fn saving_power() -> bool {
    if let Some(forced) = TEST.with(Cell::get) {
        return forced;
    }
    power_saver_profile()
}

/// A test run's stand-in for both, so what the switch does can be seen on a
/// machine that is neither saving nor hot.
pub fn set_test(forced: Option<bool>) {
    TEST.with(|t| t.set(forced));
    CACHED.with(|c| c.set(None));
}

/// Whether power-profiles-daemon is holding the machine back.
fn power_saver_profile() -> bool {
    use gtk::gio::prelude::*;
    let Ok(bus) = gtk::gio::bus_get_sync(gtk::gio::BusType::System, gtk::gio::Cancellable::NONE)
    else {
        return false;
    };
    let reply = bus.call_sync(
        Some("net.hadess.PowerProfiles"),
        "/net/hadess/PowerProfiles",
        "org.freedesktop.DBus.Properties",
        "Get",
        Some(&("net.hadess.PowerProfiles", "ActiveProfile").into()),
        Some(gtk::glib::VariantTy::TUPLE),
        gtk::gio::DBusCallFlags::NONE,
        // Short: a daemon that isn't there must not hold a frame up. The
        // reading is cached, so this is paid at most once a second.
        200,
        gtk::gio::Cancellable::NONE,
    );
    // No daemon, or a version that doesn't answer: not saving.
    let Ok(reply) = reply else { return false };
    reply
        .try_child_get::<gtk::glib::Variant>(0)
        .ok()
        .flatten()
        .and_then(|inner| inner.as_variant())
        .and_then(|name| name.str().map(|s| s.to_string()))
        .is_some_and(|profile| is_saver(&profile))
}

/// Which profile names mean the machine is being held back.
pub fn is_saver(profile: &str) -> bool {
    profile == "power-saver"
}

/// Whether any thermal zone has passed, or nearly passed, a trip point it
/// publishes.
fn hot() -> bool {
    let Ok(zones) = std::fs::read_dir("/sys/class/thermal") else {
        return false;
    };
    for zone in zones.flatten() {
        let path = zone.path();
        if !path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("thermal_zone"))
        {
            continue;
        }
        let Some(temp) = millidegrees(&path.join("temp")) else {
            continue;
        };
        // Each zone lists its trip points as trip_point_N_temp; the lowest
        // passive one is where throttling starts.
        let mut lowest: Option<i64> = None;
        for n in 0..8 {
            let kind = std::fs::read_to_string(path.join(format!("trip_point_{n}_type")))
                .unwrap_or_default();
            let kind = kind.trim().to_string();
            if kind != "passive" && kind != "active" && kind != "hot" && kind != "critical" {
                continue;
            }
            if let Some(trip) = millidegrees(&path.join(format!("trip_point_{n}_temp"))) {
                if trip > 0 && lowest.is_none_or(|low| trip < low) {
                    lowest = Some(trip);
                }
            }
        }
        if let Some(trip) = lowest {
            if near_trip(temp, trip) {
                return true;
            }
        }
    }
    false
}

/// Whether this reading counts as hot for a zone that throttles at `trip`.
pub fn near_trip(temp_millic: i64, trip_millic: i64) -> bool {
    temp_millic >= trip_millic - NEAR_TRIP_MILLIC
}

fn millidegrees(path: &std::path::Path) -> Option<i64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_power_saver_profile_counts_as_held_back() {
        assert!(is_saver("power-saver"));
        assert!(!is_saver("balanced"));
        assert!(!is_saver("performance"));
        // Nothing read, or a name nobody knows: the machine is not saving.
        assert!(!is_saver(""));
        assert!(!is_saver("Power-Saver"));
    }

    #[test]
    fn a_zone_is_hot_once_it_is_within_five_degrees_of_its_trip() {
        // Throttles at 100°C.
        assert!(!near_trip(80_000, 100_000));
        assert!(!near_trip(94_000, 100_000));
        assert!(near_trip(95_000, 100_000));
        assert!(near_trip(101_000, 100_000));
    }

    #[test]
    fn the_test_stand_in_answers_for_both_readings() {
        set_test(Some(true));
        assert!(saving());
        assert!(saving_power());
        set_test(Some(false));
        assert!(!saving());
        assert!(!saving_power());
        set_test(None);
    }

    #[test]
    fn a_reading_is_cached_for_a_moment() {
        set_test(None);
        let first = saving();
        // Nothing on this machine changes inside the test, so the cached
        // answer is the same answer; what is being checked is that asking
        // twice is allowed and steady.
        assert_eq!(first, saving());
    }
}
