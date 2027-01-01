//! Startup-only WebKitGTK memory pressure settings for the lab.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Component, Path};
use webkit6::MemoryPressureSettings;

const KIB_PER_MIB: u64 = 1024;
const BYTES_PER_MIB: u64 = 1024 * KIB_PER_MIB;
const RENDERER_TRIAL_MIB: u32 = 1024;

fn host_memory_mib() -> u64 {
    fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|lines| {
            lines.lines().find_map(|line| {
                line.strip_prefix("MemTotal:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        })
        .map(|kib| kib / KIB_PER_MIB)
        .unwrap_or(4096)
}

fn half_limit_mib(available_mib: u64) -> u32 {
    (available_mib / 2).clamp(512, 8192) as u32
}

fn ancestor_memory_max() -> Option<u64> {
    // Use the lab's unified hierarchy. An ancestor can enforce a smaller
    // ceiling than the scope's own memory.max.
    let membership = fs::read_to_string("/proc/self/cgroup").ok()?;
    let relative = membership
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))?;
    let relative = Path::new(relative);
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let hierarchy = Path::new("/sys/fs/cgroup");
    relative
        .ancestors()
        .filter_map(|scope| fs::read_to_string(hierarchy.join(scope).join("memory.max")).ok())
        .filter_map(|value| value.trim().parse::<u64>().ok())
        .min()
}

fn pressure_for_limit(limit_mib: u32) -> MemoryPressureSettings {
    let mut settings = MemoryPressureSettings::new();
    settings.set_memory_limit(limit_mib);
    settings.set_conservative_threshold(0.33);
    settings.set_strict_threshold(0.5);
    settings.set_poll_interval(30.0);
    // Leave the custom kill fraction unset. WebKit's own active/inactive
    // emergency limits are separate from these cache-reclamation settings.
    settings
}

/// Renderer and network settings, selected before either process can start.
pub(super) fn for_launch() -> (MemoryPressureSettings, MemoryPressureSettings) {
    let host_mib = host_memory_mib();
    let factory_mib = half_limit_mib(host_mib);
    let network = pressure_for_limit(factory_mib);
    if std::env::var("SEARCH_LAB").as_deref() != Ok("1") {
        return (pressure_for_limit(factory_mib), network);
    }

    let cgroup_max = ancestor_memory_max();
    let effective_mib = cgroup_max.map_or(host_mib, |bytes| host_mib.min(bytes / BYTES_PER_MIB));
    let cgroup_half_mib = half_limit_mib(effective_mib);
    let (mode, mut renderer) = match std::env::var("SEARCH_WEBKIT_PRESSURE").as_deref() {
        Ok("engine-default") => ("engine-default", MemoryPressureSettings::new()),
        Ok("cgroup-half") => ("cgroup-half", pressure_for_limit(cgroup_half_mib)),
        Ok("renderer-1024") => (
            "renderer-1024",
            pressure_for_limit(cgroup_half_mib.min(RENDERER_TRIAL_MIB)),
        ),
        Ok("factory") | Err(&std::env::VarError::NotPresent) => {
            ("factory", pressure_for_limit(factory_mib))
        }
        _ => {
            eprintln!("lab webkit pressure: invalid SEARCH_WEBKIT_PRESSURE, using factory");
            ("factory", pressure_for_limit(factory_mib))
        }
    };
    let cgroup_max_bytes = cgroup_max.map_or_else(|| "none".to_owned(), |bytes| bytes.to_string());
    eprintln!(
        "lab webkit pressure mode={mode} host_mib={host_mib} cgroup_max_bytes={cgroup_max_bytes} \
         renderer_base_mib={} conservative={} strict={} poll_s={} custom_kill_fraction={} \
         network_base_mib={factory_mib}",
        renderer.memory_limit(),
        renderer.conservative_threshold(),
        renderer.strict_threshold(),
        renderer.poll_interval(),
        renderer.kill_threshold(),
    );
    (renderer, network)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_factory_limit_is_half_the_host_memory_within_bounds() {
        let host_mib = host_memory_mib();
        let limit = half_limit_mib(host_mib);
        assert!((512..=8192).contains(&limit), "{limit} MiB");
        if (1024..16384).contains(&host_mib) {
            assert_eq!(u64::from(limit), host_mib / 2);
        }
    }
}
