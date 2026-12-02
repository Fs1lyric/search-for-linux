//! Port of Screenshots.swift: the desktop's screenshots in Downloads
//! (Settings › Downloads). One taken shows at the top of the list as it
//! lands, as Arc's Library lists them. Off unless turned on: it reads a
//! folder of yours.
//!
//! Where screenshots go: upstream reads the Mac's own setting
//! (com.apple.screencapture `location`), the Desktop unless moved. On Linux
//! the tools that take them say it with XDG_SCREENSHOTS_DIR (grimblast,
//! hyprshot), and GNOME and KDE save to Pictures/Screenshots; else Pictures.
//! The folder is watched (GFileMonitor), not polled. Only files that arrive
//! while the switch is on are added, never what was there before, and only
//! those named as a screenshot tool names them: Linux keeps no mark like the
//! Mac's kMDItemIsScreenCapture on the file.

use gtk::gio;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const KEY: &str = "downloads.screenshots";
/// Test runs only: the folder to watch instead of the desktop's.
pub const TEST_FOLDER_KEY: &str = "downloads.screenshots.folder";

/// A screenshot as it goes into Downloads (upstream's Keep, from Loot).
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub name: String,
    pub from: String,
    pub path: String,
    pub date: f64,
}

pub struct Screenshots {
    /// The folder couldn't be read.
    pub refused: RefCell<Option<PathBuf>>,
    /// Being watched.
    pub folder: RefCell<Option<PathBuf>>,
    monitor: RefCell<Option<gio::FileMonitor>>,
    /// What was in the folder already, by name: never listed.
    seen: RefCell<HashSet<String>>,
    /// Read again shortly after a change: a tool may write under another
    /// name first and rename it.
    pending: Cell<bool>,
    /// Where a new one goes; Downloads' list in the app.
    pub add: RefCell<Box<dyn Fn(Shot)>>,
    generation: Cell<u64>,
}

thread_local! {
    static SHARED: Rc<Screenshots> = Screenshots::new();
}

pub fn shared() -> Rc<Screenshots> {
    SHARED.with(|s| s.clone())
}

/// Started with the switch, at launch and whenever it changes.
pub fn follow() {
    shared().watch(crate::prefs::with(|p| p.screenshots_in_downloads()));
    crate::prefs::watch(|k| {
        if k == KEY {
            shared().watch(crate::prefs::with(|p| p.screenshots_in_downloads()));
        }
    });
}

impl Screenshots {
    pub fn new() -> Rc<Screenshots> {
        Rc::new(Screenshots {
            refused: RefCell::new(None),
            folder: RefCell::new(None),
            monitor: RefCell::new(None),
            seen: RefCell::new(HashSet::new()),
            pending: Cell::new(false),
            add: RefCell::new(Box::new(|shot: Shot| {
                crate::fetching::RECENT
                    .with(|r| r.borrow_mut().insert(0, (shot.path, String::new())));
            })),
            generation: Cell::new(0),
        })
    }

    pub fn watch(self: &Rc<Self>, on: bool) {
        self.stop();
        self.generation.set(self.generation.get() + 1);
        if !on {
            *self.refused.borrow_mut() = None;
            return;
        }
        let folder = if crate::store::testing() {
            // A test run never reads the real folder: only one it was given.
            match crate::store::settings().string(TEST_FOLDER_KEY) {
                Some(t) => PathBuf::from(t),
                None => {
                    *self.refused.borrow_mut() = None;
                    return;
                }
            }
        } else {
            location(
                std::env::var("XDG_SCREENSHOTS_DIR").ok().as_deref(),
                &pictures(),
            )
        };
        let names = list(&folder);
        self.begin(folder, names);
    }

    fn begin(self: &Rc<Self>, folder: PathBuf, names: Option<Vec<String>>) {
        *self.folder.borrow_mut() = Some(folder.clone());
        let Some(names) = names else {
            *self.refused.borrow_mut() = Some(folder);
            return;
        };
        *self.refused.borrow_mut() = None;
        *self.seen.borrow_mut() = names.into_iter().collect();
        let Ok(monitor) = gio::File::for_path(&folder)
            .monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        else {
            *self.refused.borrow_mut() = Some(folder);
            return;
        };
        let me = Rc::downgrade(self);
        let watched = folder.clone();
        monitor.connect_changed(move |_, file, _, event| {
            let Some(s) = me.upgrade() else { return };
            // The folder itself moved or went: watched again from where
            // screenshots now go.
            if matches!(
                event,
                gio::FileMonitorEvent::Deleted | gio::FileMonitorEvent::MovedOut
            ) && file.path().as_deref() == Some(watched.as_path())
            {
                s.watch(true);
                return;
            }
            s.changed();
        });
        *self.monitor.borrow_mut() = Some(monitor);
    }

    fn stop(&self) {
        if let Some(m) = self.monitor.borrow_mut().take() {
            m.cancel();
        }
        *self.folder.borrow_mut() = None;
        self.seen.borrow_mut().clear();
        self.pending.set(false);
    }

    fn changed(self: &Rc<Self>) {
        if self.pending.get() {
            return;
        }
        self.pending.set(true);
        let me = Rc::downgrade(self);
        let generation = self.generation.get();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || {
            if let Some(s) = me.upgrade()
                && s.generation.get() == generation
            {
                s.look();
            }
        });
    }

    /// The folder listed again: whatever is new, and a screenshot, goes in.
    pub fn look(&self) {
        self.pending.set(false);
        let Some(folder) = self.folder.borrow().clone() else {
            return;
        };
        let Some(names) = list(&folder) else { return };
        let mut new: Vec<String> = names
            .iter()
            .filter(|n| !self.seen.borrow().contains(*n))
            .cloned()
            .collect();
        *self.seen.borrow_mut() = names.into_iter().collect();
        new.sort();
        for name in new {
            let file = folder.join(&name);
            if !is_screenshot(&file) {
                continue;
            }
            (self.add.borrow())(Shot {
                name,
                from: "Screenshot".into(),
                path: file.to_string_lossy().into(),
                date: crate::session::now(),
            });
        }
    }
}

/// The line under "Show screenshots in Downloads". Upstream names the Mac's
/// own keys (⇧⌘3, ⇧⌘4, ⇧⌘5); on Linux the desktop's own tool takes them.
/// ScreenshotsSwitch's note beside the switch follows it: the folder that
/// can't be read. Upstream sends you to System Settings › Privacy &
/// Security; on Linux nothing asks, so it's a folder that isn't there.
pub fn detail() -> String {
    let mut line = "Screenshots you take appear in the list, ready to drag onto a page".to_string();
    if crate::prefs::with(|p| p.screenshots_in_downloads())
        && let Some(folder) = shared().refused.borrow().clone()
    {
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| folder.to_string_lossy().into_owned());
        line += &format!(" — can't see {name}: check where your screenshots are saved");
    }
    line
}

fn pictures() -> PathBuf {
    gtk::glib::user_special_dir(gtk::glib::UserDirectory::Pictures)
        .unwrap_or_else(|| gtk::glib::home_dir().join("Pictures"))
}

/// Where screenshots go now: the tools' own setting, Pictures/Screenshots
/// where GNOME and KDE save them, else Pictures; a setting naming nothing
/// there falls back the same way.
pub fn location(set: Option<&str>, pictures: &Path) -> PathBuf {
    if let Some(set) = set.map(str::trim).filter(|s| !s.is_empty()) {
        let path = if let Some(rest) = set.strip_prefix("~/") {
            gtk::glib::home_dir().join(rest)
        } else {
            PathBuf::from(set)
        };
        if path.is_dir() {
            return path;
        }
    }
    let shots = pictures.join("Screenshots");
    if shots.is_dir() {
        shots
    } else {
        pictures.to_path_buf()
    }
}

/// The names in `folder`, hidden ones left out; none when it can't be read.
fn list(folder: &Path) -> Option<Vec<String>> {
    let names = std::fs::read_dir(folder).ok()?;
    Some(
        names
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect(),
    )
}

/// The kinds a screenshot is saved as.
pub const KINDS: [&str; 10] = [
    "png", "jpg", "jpeg", "heic", "tiff", "tif", "gif", "pdf", "bmp", "webp",
];

pub fn is_screenshot(file: &Path) -> bool {
    let kind = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !KINDS.contains(&kind.as_str()) {
        return false;
    }
    file.file_name()
        .is_some_and(|n| named(&n.to_string_lossy()))
}

/// How a screenshot tool names one: the Mac's names upstream lists (in the
/// languages it is most often set to, then a date), and the Linux tools':
/// GNOME's "Screenshot From 2026-11-25 22-33-22", KDE Spectacle's
/// "Screenshot_20261125_223322", grim's "20261125_22h33m22s_grim" and
/// hyprshot's "2026-11-25-223322_hyprshot".
pub fn named(name: &str) -> bool {
    const PREFIXES: [&str; 20] = [
        "Screenshot ",
        "Screen Shot ",
        "Capture d’écran ",
        "Capture d'écran ",
        "Bildschirmfoto ",
        "Captura de pantalla ",
        "Schermafbeelding ",
        "Istantanea schermo ",
        "Skärmavbild ",
        "Skjermbilde ",
        "Skærmbillede ",
        "Näyttökuva ",
        "Zrzut ekranu ",
        "Captura de Tela ",
        "Captura de ecrã ",
        "Снимок экрана ",
        "スクリーンショット ",
        "截屏",
        "螢幕快照",
        "스크린샷 ",
    ];
    let date_follows = |rest: &str| {
        let d: Vec<char> = rest.chars().take(5).collect();
        d.len() == 5 && d[..4].iter().all(|c| c.is_ascii_digit()) && d[4] == '-'
    };
    // GNOME writes "Screenshot from 2026-…" / "Screenshot From 2026-…", so
    // a date has to follow one of the prefixes, not the first that fits.
    if PREFIXES
        .iter()
        .chain(["Screenshot from ", "Screenshot From "].iter())
        .filter_map(|p| name.strip_prefix(*p))
        .any(date_follows)
    {
        return true;
    }
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let digits = |s: &str, n: usize| s.len() == n && s.chars().all(|c| c.is_ascii_digit());
    // Spectacle: Screenshot_YYYYMMDD_HHMMSS.
    if let Some(rest) = stem.strip_prefix("Screenshot_") {
        let mut parts = rest.split('_');
        return parts.next().is_some_and(|d| digits(d, 8));
    }
    // grim: YYYYMMDD_HHhMMmSSs_grim; hyprshot: YYYY-MM-DD-HHMMSS_hyprshot.
    if let Some(rest) = stem.strip_suffix("_grim") {
        return rest.split('_').next().is_some_and(|d| digits(d, 8));
    }
    if let Some(rest) = stem.strip_suffix("_hyprshot") {
        return date_follows(rest);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_as_the_tools_name_them() {
        for name in [
            "Screenshot 2026-11-25 at 22.33.22.png",
            "Capture d’écran 2026-11-25 à 22.33.22.png",
            "Screen Shot 2019-01-02 at 10.00.00.png",
            "Bildschirmfoto 2026-11-25 um 22.33.22.png",
            "截屏2026-11-25 22.33.22.png",
            "Screenshot From 2026-11-25 22-33-22.png",
            "Screenshot from 2026-11-25 22-33-22.png",
            "Screenshot_20261125_223322.png",
            "20261125_22h33m22s_grim.png",
            "2026-11-25-223322_hyprshot.png",
        ] {
            assert!(named(name), "{name}");
        }
        for name in [
            "Screenshot.png",
            "Screenshots of the app.png",
            "holiday.png",
            "Screenshot tips 2026.png",
        ] {
            assert!(!named(name), "{name}");
        }
    }

    #[test]
    fn name_and_kind() {
        assert!(is_screenshot(Path::new(
            "/x/Screenshot 2026-11-25 at 22.40.00.png"
        )));
        assert!(
            !is_screenshot(Path::new("/x/Screenshot 2026-11-25 at 22.40.00.mov")),
            "a recording isn't listed"
        );
        assert!(!is_screenshot(Path::new("/x/anything.png")));
    }

    #[test]
    fn location_falls_back() {
        let tmp = std::env::temp_dir().join(format!("shots-{}", crate::ids::uuid()));
        let pics = tmp.join("Pictures");
        std::fs::create_dir_all(&pics).unwrap();
        assert_eq!(
            location(None, &pics),
            pics,
            "Pictures without a Screenshots folder"
        );
        std::fs::create_dir_all(pics.join("Screenshots")).unwrap();
        assert_eq!(location(None, &pics), pics.join("Screenshots"));
        let there = tmp.join("there");
        std::fs::create_dir_all(&there).unwrap();
        assert_eq!(location(Some(there.to_str().unwrap()), &pics), there);
        assert_eq!(
            location(Some("/no/such/folder"), &pics),
            pics.join("Screenshots"),
            "gone since"
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn only_new_screenshots_listed() {
        crate::move_picked::tests::on_webkit(|| {
            let folder = std::env::temp_dir().join(format!("shots-{}", crate::ids::uuid()));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("Screenshot 2026-11-25 at 09.00.00.png"), [1]).unwrap();
            let store = crate::store::settings();
            let saved = store.string(TEST_FOLDER_KEY);
            store.set(TEST_FOLDER_KEY, folder.to_string_lossy().to_string());
            let shots = Screenshots::new();
            let added = Rc::new(RefCell::new(vec![]));
            let a = added.clone();
            *shots.add.borrow_mut() = Box::new(move |s| a.borrow_mut().push(s));
            shots.watch(true);
            assert!(shots.folder.borrow().is_some());
            assert!(shots.refused.borrow().is_none());
            std::fs::write(folder.join("Screenshot 2026-11-25 at 09.05.00.png"), [2]).unwrap();
            std::fs::write(folder.join("notes.txt"), [3]).unwrap();
            std::fs::write(folder.join(".Screenshot 2026-11-25 at 09.06.00.png"), [4]).unwrap();
            let ctx = gtk::glib::MainContext::default();
            let t = std::time::Instant::now();
            while t.elapsed().as_millis() < 1500 {
                ctx.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let names: Vec<String> = added.borrow().iter().map(|s| s.name.clone()).collect();
            assert_eq!(names, ["Screenshot 2026-11-25 at 09.05.00.png"]);
            assert_eq!(added.borrow()[0].from, "Screenshot");
            // Off: nothing more.
            shots.watch(false);
            std::fs::write(folder.join("Screenshot 2026-11-25 at 09.10.00.png"), [5]).unwrap();
            let t = std::time::Instant::now();
            while t.elapsed().as_millis() < 700 {
                ctx.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(added.borrow().len(), 1);
            match saved {
                Some(s) => store.set(TEST_FOLDER_KEY, s),
                None => store.remove(TEST_FOLDER_KEY),
            }
            std::fs::remove_dir_all(&folder).unwrap();
        });
    }
}
