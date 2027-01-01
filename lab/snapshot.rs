#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

type Identities = BTreeMap<u32, u64>;

struct Stat {
    parent: u32,
    start: u64,
}

#[derive(Default)]
struct Memory {
    rss: u64,
    pss: u64,
    swap_pss: u64,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn stat(pid: u32) -> io::Result<Stat> {
    // The parenthesized comm may contain spaces and closing parentheses.
    let value = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, fields) = value
        .rsplit_once(')')
        .ok_or_else(|| invalid("malformed stat"))?;
    let fields: Vec<_> = fields.split_whitespace().collect();
    let field = |index| {
        fields
            .get(index)
            .copied()
            .ok_or_else(|| invalid("short stat"))
    };
    Ok(Stat {
        parent: field(1)?.parse().map_err(|_| invalid("invalid PPID"))?,
        start: field(19)?
            .parse()
            .map_err(|_| invalid("invalid starttime"))?,
    })
}

fn process_ids(group: &Path, ids: &mut BTreeSet<u32>) -> io::Result<()> {
    for line in fs::read_to_string(group.join("cgroup.procs"))?.lines() {
        ids.insert(line.parse().map_err(|_| invalid("invalid cgroup PID"))?);
    }
    for entry in fs::read_dir(group)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            process_ids(&entry.path(), ids)?;
        }
    }
    Ok(())
}

fn identities(group: &Path) -> io::Result<Identities> {
    let mut ids = BTreeSet::new();
    process_ids(group, &mut ids)?;
    ids.into_iter()
        .map(|pid| Ok((pid, stat(pid)?.start)))
        .collect()
}

fn escaped_children(ids: &Identities) -> io::Result<Vec<u32>> {
    let mut escaped = Vec::new();
    for item in fs::read_dir("/proc")? {
        let item = item?;
        let Ok(pid) = item.file_name().to_string_lossy().parse() else {
            continue;
        };
        if ids.contains_key(&pid) {
            continue;
        }
        // Read only ancestry and identity for processes outside the group.
        if let Ok(child) = stat(pid)
            && let Some(start) = ids.get(&child.parent)
            && *start <= child.start
            && stat(child.parent).is_ok_and(|parent| parent.start == *start)
        {
            escaped.push(pid);
        }
    }
    escaped.sort_unstable();
    Ok(escaped)
}

fn memory(pid: u32) -> io::Result<Memory> {
    let proc = PathBuf::from(format!("/proc/{pid}"));
    let text = match fs::read_to_string(proc.join("smaps_rollup")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            fs::read_to_string(proc.join("smaps"))?
        }
        value => value?,
    };
    let mut memory = Memory::default();
    let mut seen = [false; 3];
    for line in text.lines() {
        let (sum, index) = match line.split_once(':') {
            Some(("Rss", _)) => (&mut memory.rss, 0),
            Some(("Pss", _)) => (&mut memory.pss, 1),
            Some(("SwapPss", _)) => (&mut memory.swap_pss, 2),
            _ => continue,
        };
        *sum += line
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| invalid("invalid smaps value"))?;
        seen[index] = true;
    }
    if seen.contains(&false) {
        return Err(invalid("missing RSS, PSS or SwapPss"));
    }
    Ok(memory)
}

fn role(pid: u32) -> &'static str {
    let comm = fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    match comm.trim() {
        name if name.starts_with("WebKitNetwork") => "network",
        name if name.starts_with("WebKitWeb") => "renderer",
        name if name.starts_with("WebKitGPU") => "gpu",
        "search" | "pane-browser" | "pane" => "browser",
        "chromium" | "chrome" => {
            // Read only the trial Chromium and output only a role.
            let Ok(args) = fs::read(format!("/proc/{pid}/cmdline")) else {
                return "unknown";
            };
            let mut fields = args
                .split(|byte| *byte == 0)
                .filter(|field| !field.is_empty());
            let Some(argv0) = fields.next() else {
                return "unknown";
            };
            let mut switches: Vec<_> = fields.collect();
            if switches.is_empty() {
                // Linux Chromium's SetProcessTitleFromCommandLine can join argv
                // with spaces and replace the NUL-separated process title.
                switches.extend(
                    argv0
                        .split(u8::is_ascii_whitespace)
                        .filter(|word| !word.is_empty())
                        .skip(1),
                );
            }
            let kind = switches.iter().find_map(|arg| arg.strip_prefix(b"--type="));
            match kind {
                Some(b"renderer") => "renderer",
                Some(b"gpu-process") => "gpu",
                Some(b"utility")
                    if switches.contains(
                        &b"--utility-sub-type=network.mojom.NetworkService".as_slice(),
                    ) =>
                {
                    "network"
                }
                Some(b"utility" | b"zygote" | b"broker") => "other",
                // An absent switch may be a truncated title or the browser.
                _ => "unknown",
            }
        }
        _ => "other",
    }
}

fn value(text: &str, key: &str) -> io::Result<u64> {
    text.lines()
        .filter_map(|line| line.split_once(' '))
        .find_map(|(name, data)| (name == key).then_some(data))
        .and_then(|data| data.parse().ok())
        .ok_or_else(|| invalid("missing or invalid cgroup counter"))
}

fn limit(group: &Path, name: &str) -> io::Result<String> {
    let text = fs::read_to_string(group.join(name))?;
    let raw = text.trim();
    if raw == "max" {
        Ok("\"max\"".into())
    } else {
        Ok(raw
            .parse::<u64>()
            .map_err(|_| invalid("invalid cgroup limit"))?
            .to_string())
    }
}

fn pressure(group: &Path) -> io::Result<(f64, f64)> {
    let text = fs::read_to_string(group.join("memory.pressure"))?;
    let mut lines = text.lines();
    let parse = |line: &str| {
        line.split_whitespace()
            .find_map(|item| item.strip_prefix("avg10="))
            .and_then(|item| item.parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .ok_or_else(|| invalid("invalid memory PSI"))
    };
    Ok((
        parse(lines.next().ok_or_else(|| invalid("missing PSI some"))?)?,
        parse(lines.next().ok_or_else(|| invalid("missing PSI full"))?)?,
    ))
}

fn snapshot(group: &Path) -> io::Result<String> {
    let began = Instant::now();
    let before = identities(group)?;
    if before.contains_key(&std::process::id()) {
        return Err(invalid(
            "the collector must stay outside the browser cgroup",
        ));
    }

    let mut rows = Vec::new();
    let mut missing = Vec::new();
    let mut total = Memory::default();
    for (&pid, &start) in &before {
        let Ok(memory) = memory(pid) else {
            missing.push(pid);
            continue;
        };
        total.rss += memory.rss;
        total.pss += memory.pss;
        total.swap_pss += memory.swap_pss;
        rows.push(format!(
            "{{\"pid\":{pid},\"starttime_ticks\":{start},\"role\":\"{}\",\"rss_kib\":{},\"pss_kib\":{},\"swap_pss_kib\":{}}}",
            role(pid), memory.rss, memory.pss, memory.swap_pss,
        ));
    }
    let escaped = escaped_children(&before)?;
    let after = identities(group)?;
    if before != after {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "cgroup membership changed",
        ));
    }

    let events = fs::read_to_string(group.join("memory.events"))?;
    let cpu = fs::read_to_string(group.join("cpu.stat"))?;
    let (some, full) = pressure(group)?;
    let complete = !before.is_empty() && missing.is_empty() && escaped.is_empty();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    Ok(format!(
        concat!(
            "{{\"epoch_ms\":{},\"snapshot_ms\":{},\"complete\":{},\"seen\":{},",
            "\"readable\":{},\"unreadable_pids\":{:?},\"outside_child_pids\":{:?},",
            "\"rss_kib\":{},\"pss_kib\":{},\"swap_pss_kib\":{},",
            "\"memory_bytes\":{},\"memory_max_bytes\":{},\"swap_bytes\":{},",
            "\"swap_max_bytes\":{},\"cpu_usec\":{},\"memory_high_events\":{},",
            "\"memory_max_events\":{},\"oom\":{},\"oom_kill\":{},",
            "\"psi_some_avg10\":{},\"psi_full_avg10\":{},\"processes\":[{}]}}",
        ),
        stamp.as_millis(),
        began.elapsed().as_millis(),
        complete,
        before.len(),
        rows.len(),
        missing,
        escaped,
        total.rss,
        total.pss,
        total.swap_pss,
        limit(group, "memory.current")?,
        limit(group, "memory.max")?,
        limit(group, "memory.swap.current")?,
        limit(group, "memory.swap.max")?,
        value(&cpu, "usage_usec")?,
        value(&events, "high")?,
        value(&events, "max")?,
        value(&events, "oom")?,
        value(&events, "oom_kill")?,
        some,
        full,
        rows.join(","),
    ))
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let arg = args
        .next()
        .ok_or_else(|| invalid("usage: snapshot /sys/fs/cgroup/.../search-lab-RUN.scope"))?;
    let group = fs::canonicalize(arg)?;
    let scope = group
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if args.next().is_some()
        || !group.starts_with("/sys/fs/cgroup")
        || !scope.starts_with("search-lab-")
        || !scope.ends_with(".scope")
    {
        return Err(invalid("expected a dedicated search-lab-*.scope cgroup"));
    }
    for _ in 0..3 {
        match snapshot(&group) {
            Ok(line) => {
                println!("{line}");
                return Ok(());
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::Interrupted,
        "cgroup unstable after three attempts",
    ))
}
