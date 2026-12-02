//! Port of ImportFile.swift: what another browser exported to a file, brought
//! in: the way in from a browser Search can't read directly, from another
//! computer, or from Safari's own export.
//!
//! One chooser takes all of it. A bookmarks page (.html), a passwords file
//! (.csv), or Safari's own export (File › Export Browsing Data, a ZIP with
//! its bookmarks, its passwords and a history file per profile). The files in
//! that ZIP are named in the Mac's language, so they are told apart by what
//! they hold, not by their names.

use crate::bookmarks::Bookmark;
use crate::import::Place;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Swift's CancellationError.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Io(std::io::Error),
}

impl From<Cancelled> for Error {
    fn from(_: Cancelled) -> Error {
        Error::Cancelled
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Error {
        Error::Io(e)
    }
}

/// A folder of its own for what an import unpacks or copies (a Safari
/// export's Passwords.csv in the clear, another browser's databases), named
/// for this process so another copy of Search running beside it never takes
/// it for a leftover.
pub fn scratch_folder() -> PathBuf {
    std::env::temp_dir().join(format!(
        "office-import-{}-{}",
        std::process::id(),
        crate::ids::uuid().to_uppercase()
    ))
}

/// At launch: what an import left behind when Search stopped in the middle
/// of it (a crash, a force quit): folders of a process that is gone, or from
/// before they were named for one and a day old.
pub fn sweep_scratch() {
    let temp = std::env::temp_dir();
    let Ok(names) = std::fs::read_dir(&temp) else {
        return;
    };
    for entry in names.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix("office-import-") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(2, '-').collect();
        let folder = temp.join(&name);
        if let (Some(pid), 2) = (
            parts.first().and_then(|p| p.parse::<i32>().ok()),
            parts.len(),
        ) {
            // Still running (this Search, or another beside it): its own.
            // (Not ours to signal still means it is there.)
            let alive = unsafe { libc::kill(pid, 0) } == 0
                || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
            if pid as u32 == std::process::id() || alive {
                continue;
            }
        } else {
            let made = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(f64::MAX);
            if made <= 86_400.0 {
                continue;
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub message: String,
    pub completed: usize,
    pub total: Option<usize>,
}

impl Progress {
    pub fn new(message: impl Into<String>, completed: isize, total: Option<isize>) -> Progress {
        Progress {
            message: message.into(),
            completed: completed.max(0) as usize,
            total: total.map(|t| t.max(0) as usize),
        }
    }
}

struct State {
    greatest_completed: usize,
    last_message: Option<String>,
    last_emission: Option<Instant>,
    has_emitted: bool,
}

/// A cancellation flag shared with the worker. The callback is invoked
/// outside the state lock so it may safely cancel the import itself.
pub struct Control {
    progress: Box<dyn Fn(Progress) + Send + Sync>,
    cancelled: AtomicBool,
    state: Mutex<State>,
}

impl Default for Control {
    fn default() -> Control {
        Control::new(|_| {})
    }
}

impl Control {
    pub fn new(progress: impl Fn(Progress) + Send + Sync + 'static) -> Control {
        Control {
            progress: Box::new(progress),
            cancelled: AtomicBool::new(false),
            state: Mutex::new(State {
                greatest_completed: 0,
                last_message: None,
                last_emission: None,
                has_emitted: false,
            }),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn check_cancellation(&self) -> Result<(), Cancelled> {
        if self.is_cancelled() {
            Err(Cancelled)
        } else {
            Ok(())
        }
    }

    /// Reports at most about ten updates a second across all messages.
    /// Counts reset when the message changes and stay monotonic within a
    /// phase; a new phase waits for the next throttle window.
    pub fn report(&self, progress: Progress) {
        self.emit(progress, false);
    }

    fn report_final(&self, progress: Progress) {
        self.emit(progress, true);
    }

    fn emit(&self, progress: Progress, force: bool) {
        // Upstream also holds a recursive lock around the callback; one
        // worker thread reports here, so the calls are in order already.
        let (normalized, should_emit) = {
            let mut s = self.state.lock().unwrap();
            let phase_changed = s.last_message.as_deref() != Some(progress.message.as_str());
            if phase_changed {
                s.last_message = Some(progress.message.clone());
                s.greatest_completed = progress.completed;
            } else {
                s.greatest_completed = s.greatest_completed.max(progress.completed);
            }
            let completed = s.greatest_completed;
            let normalized = Progress {
                message: progress.message,
                completed,
                total: progress.total.map(|t| t.max(completed)),
            };
            let now = Instant::now();
            let enough_time = s
                .last_emission
                .is_none_or(|l| now.duration_since(l).as_secs_f64() >= 0.1);
            let should_emit = !self.is_cancelled() && (force || !s.has_emitted || enough_time);
            if should_emit {
                s.last_emission = Some(now);
                s.has_emitted = true;
            }
            (normalized, should_emit)
        };
        if should_emit {
            (self.progress)(normalized);
        }
    }
}

#[derive(Default, Debug)]
pub struct Found {
    pub bookmarks: Vec<Bookmark>,
    pub places: Vec<Place>,
    /// A passwords file's text, for Vault.take(csv:).
    pub passwords: Vec<String>,
    /// Safari's export holds passwords in the clear; said once brought in.
    /// Known by its history file, which only Safari's export has.
    pub from_safari: bool,
    safari_history: bool,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.bookmarks.is_empty() && self.places.is_empty() && self.passwords.is_empty()
    }
}

#[derive(Default)]
struct ProgressCounter {
    value: usize,
}

impl ProgressCounter {
    fn advance(&mut self, amount: usize) -> usize {
        if amount == 0 {
            return self.value;
        }
        self.value = self.value.saturating_add(amount);
        self.value
    }
}

fn last_component(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn extension(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Everything in the file or folder: one file, a folder of them, or a ZIP,
/// opened into a folder of its own and gone afterwards.
pub fn read(url: &Path, control: &Control) -> Result<Found, Error> {
    let mut counter = ProgressCounter::default();
    let mut found = Found::default();
    control.check_cancellation()?;

    let is_zip = extension(url) == "zip";
    let link = std::fs::symlink_metadata(url).ok();
    let values = std::fs::metadata(url).ok();
    if link.as_ref().is_some_and(|m| m.file_type().is_symlink()) {
        return Ok(found);
    } else if is_zip {
        if let Some(folder) = unzip(url, control, &counter)? {
            let result = collect(&folder, &mut found, control, &mut counter);
            let _ = std::fs::remove_dir_all(&folder);
            result?;
        }
    } else if values.as_ref().is_some_and(|m| m.is_dir()) {
        collect(url, &mut found, control, &mut counter)?;
    } else if values.as_ref().is_some_and(|m| m.is_file()) {
        take(url, None, &mut found, control, &mut counter)?;
    }

    if is_zip {
        found.from_safari = found.safari_history;
    }
    control.report_final(Progress::new(
        format!("{}: Files read", last_component(url)),
        counter.value as isize,
        None,
    ));
    control.check_cancellation()?;
    Ok(found)
}

fn hidden_or_link(p: &Path) -> bool {
    last_component(p).starts_with('.')
        || std::fs::symlink_metadata(p)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true)
}

/// Files directly in the folder and in its immediate child folders. Each
/// directory listing is one level only, so deeper folders are never visited.
fn collect(
    folder: &Path,
    found: &mut Found,
    control: &Control,
    counter: &mut ProgressCounter,
) -> Result<(), Error> {
    let root = folder.to_path_buf();
    let Ok(meta) = std::fs::symlink_metadata(&root) else {
        return Ok(());
    };
    if !meta.is_dir() {
        return Ok(());
    }

    control.report(Progress::new(
        format!("{}: Scanning folders", last_component(&root)),
        counter.value as isize,
        None,
    ));
    let mut files: Vec<PathBuf> = Vec::new();
    let root_items: Vec<PathBuf> = std::fs::read_dir(&root)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    control.check_cancellation()?;
    for item in root_items {
        control.check_cancellation()?;
        if hidden_or_link(&item) {
            continue;
        }
        let Ok(values) = std::fs::metadata(&item) else {
            continue;
        };
        if values.is_dir() {
            let children: Vec<PathBuf> = std::fs::read_dir(&item)
                .map(|r| r.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            control.check_cancellation()?;
            for child in children {
                control.check_cancellation()?;
                if hidden_or_link(&child)
                    || !std::fs::metadata(&child).is_ok_and(|m| m.is_file())
                    || !is_import_file(&child)
                {
                    continue;
                }
                files.push(child);
            }
            continue;
        }
        if values.is_file() && is_import_file(&item) {
            files.push(item);
        }
    }

    files.sort_by(|l, r| {
        l.to_string_lossy()
            .as_bytes()
            .cmp(r.to_string_lossy().as_bytes())
    });
    for file in files {
        control.check_cancellation()?;
        match take(&file, Some(&root), found, control, counter) {
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            // A damaged or unreadable member shouldn't hide other files from
            // a folder export.
            Err(_) => continue,
            Ok(()) => {}
        }
    }
    Ok(())
}

fn relative_path(file: &Path, root: &Path) -> Option<String> {
    let root = root.to_string_lossy();
    let base = if root.ends_with('/') {
        root.into_owned()
    } else {
        format!("{root}/")
    };
    file.to_string_lossy().strip_prefix(&base).map(String::from)
}

fn is_import_file(file: &Path) -> bool {
    ["html", "htm", "csv", "json"].contains(&extension(file).as_str())
}

fn label(file: &Path, root: Option<&Path>) -> String {
    root.and_then(|r| relative_path(file, r))
        .unwrap_or_else(|| last_component(file))
}

fn take(
    file: &Path,
    root: Option<&Path>,
    found: &mut Found,
    control: &Control,
    counter: &mut ProgressCounter,
) -> Result<(), Error> {
    control.check_cancellation()?;
    let label = label(file, root);
    match extension(file).as_str() {
        "html" | "htm" => {
            if let Some(marks) =
                crate::bookmarks_file::read(file, control, &|stage, completed, total| {
                    control.report(Progress::new(
                        format!("{label}: {stage}"),
                        completed as isize,
                        total.map(|t| t as isize),
                    ))
                })?
            {
                found.bookmarks.extend(marks);
            }
        }
        "csv" => {
            let data = read_data(file, control, &mut |completed, total| {
                control.report(Progress::new(
                    format!("{label}: Reading CSV"),
                    completed as isize,
                    total.map(|t| t as isize),
                ))
            })?;
            control.check_cancellation()?;
            if let Ok(text) = String::from_utf8(data) {
                found.passwords.push(text);
            }
        }
        "json" => {
            if let Some(places) = history(file, control, &label)? {
                found.safari_history = true;
                found.places.extend(places);
            }
        }
        _ => {}
    }
    counter.advance(1);
    control.report(Progress::new(
        format!("{label}: File complete"),
        counter.value as isize,
        None,
    ));
    Ok(())
}

/// Safari's history file: an object with "metadata" (its "data_type" says
/// "history") and "history", one entry per page: its address, its title,
/// when it was last seen in microseconds since 1970, and how often. The
/// first steps of a redirect, and pages that failed to load, are left out:
/// they aren't places anyone meant to go. None for a file that isn't
/// Safari's history at all.
fn history(file: &Path, control: &Control, label: &str) -> Result<Option<Vec<Place>>, Error> {
    let data = read_data(file, control, &mut |completed, total| {
        control.report(Progress::new(
            format!("{label}: Reading history"),
            completed as isize,
            total.map(|t| t as isize),
        ))
    })?;
    control.check_cancellation()?;
    let Ok(top) = serde_json::from_slice::<serde_json::Value>(&data) else {
        return Ok(None);
    };
    if top
        .get("metadata")
        .and_then(|m| m.get("data_type"))
        .and_then(|d| d.as_str())
        != Some("history")
    {
        return Ok(None);
    }
    let Some(entries) = top.get("history").and_then(|h| h.as_array()) else {
        return Ok(None);
    };
    control.check_cancellation()?;

    let mut places = Vec::with_capacity(entries.len());
    control.report(Progress::new(
        format!("{label}: Parsing history"),
        0,
        Some(entries.len() as isize),
    ));
    for (index, entry) in entries.iter().enumerate() {
        control.check_cancellation()?;
        if entry.get("destination_url").is_none()
            && entry
                .get("latest_visit_was_load_failure")
                .and_then(|b| b.as_bool())
                != Some(true)
        {
            if let Some(text) = entry.get("url").and_then(|u| u.as_str()) {
                if let Ok(url) = url::Url::parse(text) {
                    if url.scheme() == "http" || url.scheme() == "https" {
                        let stamp = entry
                            .get("time_usec")
                            .and_then(|t| t.as_f64())
                            .unwrap_or(0.0);
                        let last = if stamp > 0.0 {
                            stamp / 1_000_000.0 - crate::session::REFERENCE
                        } else {
                            crate::session::now()
                        };
                        let count = entry
                            .get("visits_count")
                            .and_then(|c| c.as_i64())
                            .unwrap_or(1);
                        places.push(Place {
                            url: text.to_string(),
                            title: entry
                                .get("title")
                                .and_then(|t| t.as_str())
                                .unwrap_or("")
                                .to_string(),
                            count: count.max(1),
                            last,
                        });
                    }
                }
            }
        }
        if index % 64 == 63 || index == entries.len() - 1 {
            control.report(Progress::new(
                format!("{label}: Parsing history"),
                index as isize + 1,
                Some(entries.len() as isize),
            ));
        }
    }
    control.check_cancellation()?;
    Ok(Some(places))
}

/// Reads a file in bounded chunks. The caller receives byte-count progress
/// and cancellation is checked between every read.
pub fn read_data(
    file: &Path,
    control: &Control,
    did_read: &mut dyn FnMut(usize, Option<usize>),
) -> Result<Vec<u8>, Error> {
    control.check_cancellation()?;
    let mut handle = std::fs::File::open(file)?;
    let mut data = Vec::new();
    let mut completed = 0;
    let total = handle.metadata().ok().map(|m| m.len() as usize);
    did_read(0, total);
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        control.check_cancellation()?;
        let n = handle.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
        completed += n;
        did_read(completed, total);
    }
    control.check_cancellation()?;
    Ok(data)
}

/// The ZIP opened into a folder of its own (by bsdtar, where the Mac uses
/// its own ditto). Its child is stopped if the import is cancelled, and the
/// temporary folder is removed on every unsuccessful path.
fn unzip(
    zip: &Path,
    control: &Control,
    counter: &ProgressCounter,
) -> Result<Option<PathBuf>, Error> {
    let folder = scratch_folder();
    let remove = |f: &Path| {
        let _ = std::fs::remove_dir_all(f);
    };

    if let Err(e) = control.check_cancellation() {
        remove(&folder);
        return Err(e.into());
    }
    if std::fs::create_dir_all(&folder).is_err() {
        return Ok(None);
    }
    let child = std::process::Command::new("bsdtar")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(&folder)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut process) = child else {
        remove(&folder);
        return Ok(None);
    };

    let status = loop {
        if control.check_cancellation().is_err() {
            terminate(&mut process);
            remove(&folder);
            return Err(Error::Cancelled);
        }
        match process.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(_) => {
                terminate(&mut process);
                remove(&folder);
                return Ok(None);
            }
        }
        control.report(Progress::new(
            format!("{}: Extracting ZIP", last_component(zip)),
            counter.value as isize,
            None,
        ));
        std::thread::sleep(std::time::Duration::from_millis(25));
    };
    if let Err(e) = control.check_cancellation() {
        remove(&folder);
        return Err(e.into());
    }
    if !status.success() {
        remove(&folder);
        return Ok(None);
    }
    control.report(Progress::new(
        format!("{}: ZIP extracted", last_component(zip)),
        counter.value as isize,
        None,
    ));
    Ok(Some(folder))
}

fn terminate(process: &mut std::process::Child) {
    if let Ok(Some(_)) = process.try_wait() {
        return;
    }
    unsafe {
        libc::kill(process.id() as i32, libc::SIGTERM);
    }
    let deadline = Instant::now() + std::time::Duration::from_millis(250);
    while matches!(process.try_wait(), Ok(None)) && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if matches!(process.try_wait(), Ok(None)) {
        let _ = process.kill();
    }
    let _ = process.wait();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("import-file-{tag}-{}", crate::ids::uuid()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_bookmark(title: &str, url: &str, to: &Path) {
        std::fs::write(
            to,
            format!(r#"<DL><p><DT><A HREF="{url}">{title}</A></DL><p>"#),
        )
        .unwrap();
    }

    #[test]
    fn folder_reads_only_root_and_immediate_files_in_lexicographic_order() {
        let root = temp_dir("root");
        let outside = temp_dir("outside");
        let prefix = root.join("a");
        let sibling = root.join("a-branch");
        let deep = prefix.join("deep");
        let hidden = root.join(".hidden");
        for d in [&prefix, &sibling, &deep, &hidden] {
            std::fs::create_dir_all(d).unwrap();
        }
        write_bookmark("Root", "https://root.example/", &root.join("a.html"));
        write_bookmark(
            "Inside",
            "https://inside.example/",
            &prefix.join("inside.html"),
        );
        write_bookmark(
            "Sibling",
            "https://sibling.example/",
            &sibling.join("inside.html"),
        );
        write_bookmark("Deep", "https://deep.example/", &deep.join("too-deep.html"));
        write_bookmark(
            "Hidden",
            "https://hidden.example/",
            &root.join(".hidden.html"),
        );
        write_bookmark(
            "Hidden folder",
            "https://hidden-folder.example/",
            &hidden.join("hidden.html"),
        );
        let outside_file = outside.join("outside.html");
        write_bookmark("Symlink", "https://outside.example/", &outside_file);
        std::os::unix::fs::symlink(&outside_file, root.join("linked.html")).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("linked-folder")).unwrap();

        let first = read(&root, &Control::default()).unwrap();
        let second = read(&root, &Control::default()).unwrap();
        let titles = |f: &Found| {
            f.bookmarks
                .iter()
                .map(|b| b.title.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(&first), ["Sibling", "Root", "Inside"]);
        assert_eq!(titles(&second), ["Sibling", "Root", "Inside"]);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn progress_resets_for_new_stages_and_throttles_repeated_updates() {
        let updates = Arc::new(Mutex::new(Vec::<Progress>::new()));
        let u = updates.clone();
        let control = Control::new(move |p| u.lock().unwrap().push(p));
        let started = Instant::now();
        control.report(Progress::new("Reading file", 0, Some(100_000)));
        for count in 1..=10_000 {
            control.report(Progress::new("Reading file", count, Some(100_000)));
        }
        std::thread::sleep(std::time::Duration::from_millis(120));
        control.report(Progress::new("Saving passwords", 0, Some(3)));
        std::thread::sleep(std::time::Duration::from_millis(120));
        control.report(Progress::new("Saving passwords", 3, Some(3)));
        let captured = updates.lock().unwrap().clone();
        let elapsed = started.elapsed().as_secs_f64();
        assert!(captured.len() <= (elapsed / 0.1) as usize + 1);
        assert_eq!(captured.first().map(|p| p.completed), Some(0));
        let saving = captured.iter().find(|p| p.message == "Saving passwords");
        assert_eq!(
            saving.map(|p| p.completed),
            Some(0),
            "a new phase should reset its displayed count"
        );
        assert_eq!(captured.last().map(|p| p.completed), Some(3));
        assert_eq!(captured.last().and_then(|p| p.total), Some(3));
    }

    #[test]
    fn progress_throttle_bounds_rapid_distinct_file_messages() {
        let count = Arc::new(Mutex::new(0usize));
        let c = count.clone();
        let control = Control::new(move |_| *c.lock().unwrap() += 1);
        let started = Instant::now();
        control.report(Progress::new("Folder: Scanning", 0, None));
        for index in 1..=5_000 {
            control.report(Progress::new(
                format!("file-{index}: File complete"),
                1,
                None,
            ));
        }
        let elapsed = started.elapsed().as_secs_f64();
        assert!(*count.lock().unwrap() <= (elapsed / 0.1) as usize + 1);
    }

    #[test]
    fn password_csv_precancel_and_progress_never_contains_its_contents() {
        let root = temp_dir("csv");
        let file = root.join("Passwords.csv");
        std::fs::write(
            &file,
            "url,username,password\nhttps://a.example,me,secret-value\n",
        )
        .unwrap();
        let control = Control::default();
        control.cancel();
        assert!(matches!(read(&file, &control), Err(Error::Cancelled)));

        let messages = Arc::new(Mutex::new(Vec::<String>::new()));
        let m = messages.clone();
        let control = Control::new(move |p| m.lock().unwrap().push(p.message));
        let found = read(&file, &control).unwrap();
        assert_eq!(found.passwords.len(), 1);
        assert!(
            messages
                .lock()
                .unwrap()
                .iter()
                .all(|m| !m.contains("secret-value"))
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn safari_history_is_kept_and_redirects_and_failures_left_out() {
        let root = temp_dir("safari");
        let file = root.join("History.json");
        std::fs::write(
            &file,
            r#"{"metadata":{"data_type":"history"},"history":[
                {"url":"https://kept.example/","title":"Kept","time_usec":1700000000000000,"visits_count":3},
                {"url":"https://redirect.example/","destination_url":"https://kept.example/"},
                {"url":"https://failed.example/","latest_visit_was_load_failure":true},
                {"url":"ftp://other.example/"}]}"#,
        )
        .unwrap();
        let found = read(&file, &Control::default()).unwrap();
        assert_eq!(found.places.len(), 1);
        assert_eq!(found.places[0].title, "Kept");
        assert_eq!(found.places[0].count, 3);
        assert!(!found.from_safari, "only a ZIP says it came from Safari");
        let _ = std::fs::remove_dir_all(&root);
    }
}
