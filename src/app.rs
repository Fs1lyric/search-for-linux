//! Port of App.swift: the application, its one launch and its windows.

#![forbid(unsafe_code)]

use gtk::prelude::*;

/// The desktop application id (upstream's bundle id is com.officecommun.search).
pub const APP_ID: &str = "app.searchbrowser.Search";

pub fn run() {
    // `--import-check`: what a bring-over would find, as counts only —
    // nothing is decrypted and no key is asked for (ImportPanel's counting).
    if std::env::args().any(|a| a == "--import-check") {
        for which in crate::import_panel::installed() {
            let seen = crate::import_panel::preview(&which, None);
            println!(
                "{}: {}",
                which.name(),
                crate::import_panel::detail(&which, &seen)
            );
        }
        return;
    }
    crate::links::watch_for_trouble();
    // Plain rendering where the GPU path is known to stall under Xvfb or
    // old drivers; WebKit decides otherwise.
    let app = gtk::Application::builder()
        .application_id(if crate::store::testing() {
            "app.searchbrowser.Search.test"
        } else {
            APP_ID
        })
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    // `--launcher`: the address field from any app (Launcher.swift), raised
    // in the Search that is running; the desktop binds the key to this.
    let launcher = std::env::args().any(|a| a == "--launcher");
    let raise = gtk::gio::SimpleAction::new("launcher", None);
    raise.connect_activate(|_, _| {
        let Some(app) = gtk::gio::Application::default().and_downcast::<gtk::Application>() else {
            return;
        };
        let w = match crate::windows::front() {
            Some(w) => w,
            None => {
                let w = crate::windows::open(&app);
                crate::links::hand(&w.browser);
                w.window.set_visible(false);
                w
            }
        };
        crate::launcher::toggle(&app, &w.browser);
    });
    app.add_action(&raise);
    app.add_main_option(
        "launcher",
        gtk::glib::Char::from(b'l'),
        gtk::glib::OptionFlags::NONE,
        gtk::glib::OptionArg::None,
        "Raise the address field from any app",
        None,
    );
    // `--new-window`: New Window in the launcher's menu (the Dock icon's
    // menu upstream, Links.swift's applicationDockMenu), in the Search that
    // is running.
    let fresh = gtk::gio::SimpleAction::new("new-window", None);
    fresh.connect_activate(|_, _| {
        if let Some(app) = gtk::gio::Application::default().and_downcast::<gtk::Application>() {
            crate::windows::new_window(&app);
        }
    });
    app.add_action(&fresh);
    app.add_main_option(
        "new-window",
        gtk::glib::Char::from(b'n'),
        gtk::glib::OptionFlags::NONE,
        gtk::glib::OptionArg::None,
        "Open a new window",
        None,
    );
    // The GApplication primary owns the profile. A same-session invocation
    // remains a remote client and can still forward URLs and actions.
    let profile_lock = std::rc::Rc::new(std::cell::RefCell::new(None));
    let profile_ready = std::rc::Rc::new(std::cell::Cell::new(false));
    let startup_ready = profile_ready.clone();
    app.connect_startup(move |app| {
        let path = crate::store::folder();
        let locked = std::fs::create_dir_all(&path).and_then(|_| {
            std::fs::OpenOptions::new().read(true).write(true).create(true)
                .truncate(false)
                .open(path.join("profile.lock"))
        });
        let locked = locked.and_then(|file| {
            file.try_lock().map_err(std::io::Error::from)?;
            Ok(file)
        });
        match locked {
            Ok(file) => {
                *profile_lock.borrow_mut() = Some(file);
                startup_ready.set(true);
            }
            Err(error) => {
                eprintln!("Search profile is in use or cannot be locked: {error}");
                let hold = app.hold();
                let dialog = gtk::AlertDialog::builder()
                    .message("Search cannot open this profile")
                    .detail("The profile is already open in another session or cannot be locked. Close the other Search session and try again. Your data was not changed.")
                    .modal(true)
                    .build();
                dialog.choose(None::<&gtk::Window>, None::<&gtk::gio::Cancellable>, move |_| {
                    drop(hold);
                    std::process::exit(75);
                });
                return;
            }
        }
        crate::style::apply();
        crate::style::watch_look();
        crate::internal_pages::register();
        // Chrome extensions: the engine's answers set and the enabled ones
        // loaded, before the first tab is made (Extensions.start).
        crate::extensions::start();
        crate::one_window::watch();
        crate::shield::compile();
        crate::scrollbars::follow();
        crate::auto_scroll::follow();
        crate::video_keys::follow();
        crate::wheel_glide::follow();
        crate::screenshots::follow();
        crate::site_styles::follow();
        crate::me_card::follow();
        // The key that raises the field from any app, asked of the desktop's
        // GlobalShortcuts portal (HotKey.swift, upstream's Launcher.start).
        crate::hot_key::start();
        // Not upstream: what held the window, written down when Hyprland
        // would call it not responding (stall.rs).
        crate::stall::start();
    });
    let activate_ready = profile_ready.clone();
    app.connect_activate(move |app| {
        if !activate_ready.get() {
            return;
        }
        if let Some(w) = app.active_window() {
            w.present();
            return;
        }
        let w = crate::windows::open(app);
        crate::links::hand(&w.browser);
        crate::links::set_launched();
        crate::live_folders::start();
        if launcher {
            app.activate_action("launcher", None);
        }
        if let Ok(steps) = std::env::var("SEARCH_OPEN") {
            crate::app::script(&w, &steps);
        }
        std::mem::forget(w);
    });
    // Links from other apps (Links.swift's Apple Events): kept until the
    // window says it is ready for them.
    app.connect_open(move |app, files, _| {
        if !profile_ready.get() {
            return;
        }
        for f in files {
            crate::links::take(&f.uri());
        }
        app.activate();
    });
    app.connect_shutdown(|_| crate::import_panel::cancel_all_file_imports());
    if launcher && app.register(gtk::gio::Cancellable::NONE).is_ok() && app.is_remote() {
        app.activate_action("launcher", None);
        return;
    }
    if std::env::args().any(|a| a == "--new-window")
        && app.register(gtk::gio::Cancellable::NONE).is_ok()
        && app.is_remote()
    {
        app.activate_action("new-window", None);
        return;
    }
    app.run();
}

/// A card over the page with the window dimmed behind it, coming and going
/// the way App.swift's `sheet` does: the dim fades, the card grows from
/// 0.97 with it, both on Motion.settle.
pub fn sheet_shown(
    over: &impl gtk::prelude::IsA<gtk::Widget>,
    card: &impl gtk::prelude::IsA<gtk::Widget>,
    shown: bool,
) {
    crate::motion_run::fade_visible(over, shown, crate::design::motion::settle_curve());
    crate::motion_run::show_scaled(
        card,
        true,
        0.97,
        crate::motion_run::Anchor::Center,
        crate::design::motion::settle_curve(),
    );
}

/// Steps for a headless run (SEARCH_OPEN="url:…;wait:2;cmd:new-tab;type:…;shot:path;quit").
pub fn script(w: &std::rc::Rc<crate::windows::Window>, steps: &str) {
    let sep = if steps.contains('\n') { '\n' } else { ';' };
    let steps: Vec<String> = steps
        .split(sep)
        .map(String::from)
        .filter(|s| !s.is_empty())
        .collect();
    run_steps(w.clone(), steps, 0);
}

/// The first widget under `root` wearing `class`, breadth first: a test
/// run's way to a piece of the window the Window struct doesn't hold.
fn found(root: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
    let mut queue = std::collections::VecDeque::from([root.clone()]);
    while let Some(widget) = queue.pop_front() {
        // Only one on screen: a panel drawn for a tab that was put away
        // is still in the tree, with nothing laid out in it.
        if widget.has_css_class(class) && widget.is_mapped() {
            return Some(widget);
        }
        let mut child = widget.first_child();
        while let Some(c) = child {
            child = c.next_sibling();
            queue.push_back(c);
        }
    }
    None
}

fn run_steps(w: std::rc::Rc<crate::windows::Window>, steps: Vec<String>, i: usize) {
    let Some(step) = steps.get(i).cloned() else {
        return;
    };
    let (kind, arg) = step
        .split_once(':')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap_or((step.clone(), String::new()));
    let mut delay = 0.3;
    if std::env::var_os("SEARCH_SAY_STEPS").is_some() {
        eprintln!("STEP {i}: {step}");
    }
    match kind.as_str() {
        "url" => {
            w.browser.open(Some(&arg), false);
        }
        "lab" if std::env::var("SEARCH_LAB").as_deref() == Ok("1") => {
            if let Some(url) = arg.strip_prefix("behind ") {
                w.browser.open(Some(url), true);
            } else if arg == "sleep-idle" {
                w.browser.sleep_idle_within(Some(0.0));
            } else if arg == "state" {
                let tabs = w.browser.tabs.borrow();
                let active = w.browser.active();
                for (index, tab) in tabs.iter().enumerate() {
                    eprintln!(
                        "lab tab={} active={} built={} loading={} failed={}",
                        index + 1,
                        active.as_ref().is_some_and(|active| active.id == tab.id),
                        tab.built().is_some(),
                        tab.loading.get(),
                        tab.failure.borrow().is_some(),
                    );
                }
            }
        }
        "wait" => delay = arg.parse().unwrap_or(1.0),
        // Holds the main thread, as a stall would (stall.rs's probe).
        "block" => std::thread::sleep(std::time::Duration::from_secs_f64(
            arg.parse().unwrap_or(3.0),
        )),
        "cmd" => {
            let _ =
                gtk::prelude::WidgetExt::activate_action(&w.window, &format!("win.{arg}"), None);
        }
        "type" => {
            *w.browser.typed.borrow_mut() = arg.clone();
            w.browser.tell(crate::browser::Event::Field);
        }
        "go" => w.browser.commit(&arg),
        "tree" => {
            for t in w.browser.tabs.borrow().iter() {
                let mut chain = vec![];
                let mut at = t.built().map(|v| v.upcast::<gtk::Widget>());
                while let Some(x) = at {
                    chain.push(format!(
                        "{}{}{}x{}{}",
                        x.type_().name(),
                        if x.is_visible() { "" } else { "(hidden)" },
                        x.width(),
                        x.height(),
                        if x.is_mapped() { "" } else { "(unmapped)" }
                    ));
                    at = x.parent();
                }
                eprintln!(
                    "tree {}: {} [{}x{}]",
                    t.label(),
                    chain.join(" < "),
                    t.built().map(|v| v.width()).unwrap_or(0),
                    t.built().map(|v| v.height()).unwrap_or(0)
                );
            }
        }
        "x" => {
            // Real clicks and keys through XTEST (tools/xin.py), for tests.
            let tool = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/xin.py");
            let args: Vec<&str> = arg.split(' ').collect();
            let mut run = std::process::Command::new("python3");
            run.arg(tool).args(&args);
            // A glide goes on while the main loop runs: a drag's XDND
            // round trips need it (follow it with a wait).
            if args.first() == Some(&"glide") {
                let _ = run.spawn();
            } else {
                let _ = run.status();
            }
        }
        // A script's answer, said: jsay:<expression>.
        "jsay" => {
            if let Some(v) = w.browser.active().and_then(|t| t.built()) {
                use webkit6::prelude::*;
                v.evaluate_javascript(&arg, None, None, gtk::gio::Cancellable::NONE, |r| match r {
                    Ok(v) => eprintln!(
                        "say js: {}",
                        v.to_json(0).map(|s| s.to_string()).unwrap_or_default()
                    ),
                    Err(e) => eprintln!("say js: error {e}"),
                });
            }
        }
        "js" => {
            if let Some(v) = w.browser.active().and_then(|t| t.built()) {
                use webkit6::prelude::*;
                v.evaluate_javascript(&arg, None, None, gtk::gio::Cancellable::NONE, |_| {});
            }
        }
        "shot" => crate::app::shot(&w.window, &arg),
        // `shotx:PATH`: the whole X screen through ImageMagick, for what a
        // window's own snapshot can't see — a popover or a menu, which GTK
        // gives a surface of its own (the Colour… picker, a space's menu).
        "shotx" => {
            let _ = std::process::Command::new("import")
                .args(["-window", "root", &arg])
                .status();
        }
        // A screenshot of another of the app's windows, by its title.
        "shotwin" => {
            let (title, path) = arg.rsplit_once(' ').unwrap_or((&arg, "/tmp/shot.png"));
            if let Some(app) = w.window.application() {
                for win in gtk::Window::list_toplevels() {
                    if let Ok(win) = win.downcast::<gtk::Window>() {
                        if std::env::var_os("SEARCH_TRACE").is_some() {
                            eprintln!("window: {:?}", win.title());
                        }
                        if win.title().as_deref() == Some(title) {
                            crate::app::shot_any(&win, path);
                        }
                    }
                }
                let _ = app;
            }
        }
        "quit" => {
            w.browser.save_now();
            crate::store::Disk::drain();
            // A moment for a screenshot just asked for to reach the disk.
            let win = w.window.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || {
                if let Some(app) = win.application() {
                    app.quit();
                }
            });
            return;
        }
        // `media:WHAT ID`: a tab heard playing or quiet, as WebKitGTK's
        // is-playing-audio would say it (upstream's Bench "sound" step).
        // Sound itself can't be played in a headless run, so this is how
        // the player's row is driven there. noisy|quiet|still|play|away.
        "media" => {
            let (what, id) = arg.split_once(' ').unwrap_or((&arg, "@active"));
            let id = if id == "@active" {
                w.browser.active().map(|t| t.id.clone()).unwrap_or_default()
            } else {
                id.to_string()
            };
            if let Some(tab) = w.browser.tab(&id) {
                match what {
                    "noisy" => tab.heard(true),
                    "quiet" => tab.heard(false),
                    "still" => tab.still(),
                    "play" => tab.play_again(),
                    "away" => tab.hand_pause(),
                    _ => {}
                }
            }
        }
        // `save:PATH` / `pdf:PATH`: Save Page As… and Export as PDF…
        // without their dialog, for a headless check.
        "save" => {
            if let Some(t) = w.browser.active() {
                w.browser.save_page_to(&t, std::path::PathBuf::from(&arg));
            }
        }
        "pdf" => {
            if let Some(t) = w.browser.active() {
                w.browser.export_pdf_to(&t, std::path::PathBuf::from(&arg));
            }
        }
        // `say:WHAT`: one line on stderr for a headless check to read —
        // `active` (the tab in front), `field` (the address field's state),
        // `tabs` (every open tab, in the row's order).
        // The step after it follows at once, so a `wait` of its own times
        // what the switch set off.
        // `pref:sidebar=true`: a switch flipped while it runs, so what a
        // change animates can be seen (Settings does this on a Mac).
        "pref" => {
            if let Some((key, value)) = arg.split_once('=') {
                let v = serde_json::from_str(value).unwrap_or_else(|_| value.into());
                crate::prefs::with(|p| p.set_raw(key, v));
            }
            delay = 0.0;
        }
        // Extensions, added without the question (a test run's own world):
        // ext:folder=/path, ext:crx=/path.crx, ext:store=<id or link>,
        // ext:press=<id> (its action, as the button is pressed).
        "ext" => {
            let (how, what) = arg.split_once('=').unwrap_or((arg.as_str(), ""));
            let done = match how {
                "folder" => crate::extensions::install_folder(std::path::Path::new(what), false),
                "crx" => crate::extensions::install_crx_file(std::path::Path::new(what), false),
                "store" => crate::extensions::install_from_text(what, false),
                "press" => {
                    // By id or by name.
                    let id = crate::extensions::installed()
                        .into_iter()
                        .find(|i| i.id == what || i.name == what)
                        .map(|i| i.id);
                    match (id, found(w.window.upcast_ref(), "extension-doors")) {
                        (Some(id), Some(anchor)) => {
                            crate::extensions_ui::press(&w.browser, &id, &anchor);
                            Ok(())
                        }
                        (None, _) => Err(format!("no extension {what}")),
                        (_, None) => Err("the extensions door isn't on screen".into()),
                    }
                }
                _ => Err(format!("ext: {how}?")),
            };
            if let Err(why) = done {
                eprintln!("say ext: {why}");
            }
        }
        "say" => match arg.as_str() {
            // What is installed and loaded, for a test run to read.
            "extensions" => {
                for item in crate::extensions::installed() {
                    let c = crate::platform::web_extension::controller::shared().context(&item.id);
                    eprintln!(
                        "say extension: {} | {} | {} | enabled={} loaded={} pages={} background={} rulesets={:?} errors={:?}",
                        item.id,
                        item.name,
                        item.version,
                        item.enabled,
                        c.is_some(),
                        c.as_ref().map(|c| c.pages.borrow().len()).unwrap_or(0),
                        c.as_ref().is_some_and(|c| c.background_page().is_some()),
                        c.as_ref()
                            .map(|c| crate::extension_dnr::enabled_rulesets(c))
                            .unwrap_or_default(),
                        c.as_ref()
                            .map(|c| c.errors.borrow().clone())
                            .unwrap_or_default(),
                    );
                }
            }
            "active" => eprintln!(
                "say active: {} | {}",
                w.browser.active().map(|t| t.label()).unwrap_or_default(),
                w.browser
                    .active()
                    .and_then(|t| t.address())
                    .unwrap_or_default()
            ),
            // Where the window's chrome stands this frame: enough to tell a
            // slide from a jump without looking at a picture.
            "chrome" => eprintln!(
                "say chrome: column={} side={}/{:.3} strip={}/{:.3} reduced={}",
                w.chrome_reading().0,
                w.chrome_reading().1,
                w.chrome_reading().2,
                w.chrome_reading().3,
                w.chrome_reading().4,
                crate::design::motion::reduced(),
            ),
            "field" => eprintln!(
                "say field: editing={} switching={} typed={:?}",
                w.browser.editing.get(),
                w.browser.switching.get(),
                w.browser.typed.borrow()
            ),
            // The rows your card put under the box the caret is in, and
            // which box the page said it was (me_card.rs).
            "contacts" => eprintln!(
                "say contacts: box={:?} rows={}",
                w.browser
                    .active()
                    .and_then(|t| t.field_contact.borrow().clone()),
                w.browser
                    .suggesting()
                    .map(|l| l
                        .contacts
                        .iter()
                        .map(|c| format!("{} ({})", c.title, c.detail))
                        .collect::<Vec<_>>()
                        .join(" | "))
                    .unwrap_or_else(|| "none".into())
            ),
            "tabs" => eprintln!(
                "say tabs: {}",
                w.browser
                    .tabs
                    .borrow()
                    .iter()
                    .map(|t| t.label())
                    .collect::<Vec<_>>()
                    .join(" | ")
            ),
            // Where the switcher's faint rectangle stands this frame.
            "pick" => match found(w.window.upcast_ref(), "tab-card-chosen") {
                Some(mark) => eprintln!(
                    "say pick: x={} y={} width={} height={} opacity={:.3} moving={} realized={}",
                    mark.margin_start(),
                    mark.margin_top(),
                    mark.width(),
                    mark.height(),
                    mark.opacity(),
                    crate::motion_run::running(&mark, "chosen"),
                    mark.is_realized(),
                ),
                None => eprintln!("say pick: none"),
            },
            // Where Settings' rail white stands this frame, so a slide
            // down the rail can be told from a jump.
            "rail" => match found(w.window.upcast_ref(), "settings-chosen") {
                Some(mark) => eprintln!(
                    "say rail: y={} height={} opacity={:.3} reduced={} moving={}",
                    mark.margin_top(),
                    mark.height(),
                    mark.opacity(),
                    crate::design::motion::reduced(),
                    crate::motion_run::running(&mark, "chosen"),
                ),
                None => eprintln!("say rail: none"),
            },
            // The space row's buttons, each as which widget it is and
            // whether it is live, so a switch that rebuilds them can be told
            // from one that keeps them.
            "spaces" => match found(w.window.upcast_ref(), "space-buttons") {
                Some(row) => {
                    let mut out = vec![];
                    let mut at = row.first_child();
                    while let Some(x) = at {
                        out.push(format!(
                            "{:p}{}",
                            x.as_ptr(),
                            if x.has_css_class("live") { "*" } else { "" }
                        ));
                        at = x.next_sibling();
                    }
                    eprintln!("say spaces: {}", out.join(" "));
                }
                None => eprintln!("say spaces: none"),
            },
            // Where the first Segmented's white stands this frame.
            "seg" => match found(w.window.upcast_ref(), "seg-white") {
                Some(mark) => eprintln!(
                    "say seg: x={} width={} opacity={:.3} moving={}",
                    mark.margin_start(),
                    mark.width(),
                    mark.opacity(),
                    crate::motion_run::running(&mark, "chosen"),
                ),
                None => eprintln!("say seg: none"),
            },
            // The space dot: the icon it shows, whether a push is running,
            // and every name it has said beside itself.
            "dot" => match found(w.window.upcast_ref(), "space-dot") {
                Some(b) => {
                    let stack = b
                        .first_child()
                        .and_then(|s| s.downcast::<gtk::Stack>().ok());
                    let name = b
                        .next_sibling()
                        .and_then(|l| l.downcast::<gtk::Label>().ok());
                    eprintln!(
                        "say dot: showing={} pushing={} name={:?}/{:.2}",
                        stack
                            .as_ref()
                            .and_then(|s| s.visible_child_name())
                            .unwrap_or_default(),
                        stack.as_ref().is_some_and(|s| s.is_transition_running()),
                        name.as_ref()
                            .map(|l| l.label().to_string())
                            .unwrap_or_default(),
                        name.as_ref()
                            .filter(|l| l.is_visible())
                            .map_or(0.0, |l| l.opacity()),
                    );
                }
                None => eprintln!("say dot: none"),
            },
            // The first switch on show: on or off, and where its knob stands.
            "sw" => match found(w.window.upcast_ref(), "sw")
                .and_then(|b| b.downcast::<gtk::Button>().ok())
            {
                Some(b) => {
                    let (on, x) = crate::switch::reading(&b);
                    eprintln!("say sw: on={on} knob={x}");
                }
                None => eprintln!("say sw: none"),
            },
            _ => eprintln!("say: {arg}?"),
        },
        // `scroll:PX`: the innermost scroller on show that has somewhere to
        // go (Settings' page, a list) moved PX down from its top, so a row
        // under the fold can be shot. The step after it follows at once.
        "scroll" => {
            let mut queue =
                std::collections::VecDeque::from([w.window.clone().upcast::<gtk::Widget>()]);
            let mut last: Option<gtk::ScrolledWindow> = None;
            while let Some(x) = queue.pop_front() {
                if let Some(sc) = x.downcast_ref::<gtk::ScrolledWindow>() {
                    let a = sc.vadjustment();
                    if sc.is_mapped() && a.upper() > a.page_size() {
                        last = Some(sc.clone());
                    }
                }
                let mut c = x.first_child();
                while let Some(y) = c {
                    c = y.next_sibling();
                    queue.push_back(y);
                }
            }
            if let Some(sc) = last {
                sc.vadjustment().set_value(arg.parse().unwrap_or(0.0));
            }
            delay = 0.0;
        }
        // `sw`: a press on the first switch on show, so the knob's move can
        // be timed. The step after it follows at once.
        "sw" => {
            if let Some(b) =
                found(w.window.upcast_ref(), "sw").and_then(|b| b.downcast::<gtk::Button>().ok())
            {
                b.emit_clicked();
            }
            delay = 0.0;
        }
        // `seg:N`: a press on the Nth word of the first Segmented on show,
        // so the white's slide can be timed. The step after it follows at
        // once.
        "seg" => {
            if let Some(row) = found(w.window.upcast_ref(), "seg-row") {
                let mut at = row.first_child();
                for _ in 0..arg.parse::<usize>().unwrap_or(0) {
                    at = at.and_then(|x| x.next_sibling());
                }
                if let Some(b) = at.and_then(|x| x.downcast::<gtk::Button>().ok()) {
                    b.emit_clicked();
                }
            }
            delay = 0.0;
        }
        // `page:PAGE`: a press on one of Settings' rail rows, named as the
        // url names it (`general`, `privacy`), so what the press animates
        // can be timed. The step after it follows at once.
        "page" => {
            let title = crate::settings::page_title_of(&arg);
            if let Some(button) = found(w.window.upcast_ref(), "settings-page").and_then(|first| {
                let mut at = Some(first);
                while let Some(widget) = at {
                    if widget
                        .downcast_ref::<gtk::Button>()
                        .and_then(crate::settings_panel::rail_title)
                        .is_some_and(|l| l == title)
                    {
                        return widget.downcast::<gtk::Button>().ok();
                    }
                    at = widget.next_sibling();
                }
                None
            }) {
                button.emit_clicked();
            } else {
                eprintln!("page: no such row: {arg}");
            }
            delay = 0.0;
        }
        // `link:URL`: an address handed over as another app would.
        "link" => crate::links::take(&arg),
        // The whole (Xvfb) screen, popovers and other windows included.
        "screen" => {
            let _ = std::process::Command::new("import")
                .args(["-window", "root", &arg])
                .status();
        }
        // `act:name ARG`: a window action with a string (@active = the tab
        // in front's id, @group = the first tab group's).
        "act" => {
            let (name, a) = arg.split_once(' ').unwrap_or((&arg, ""));
            let a = if a == "@active" {
                w.browser.active().map(|t| t.id.clone()).unwrap_or_default()
            } else if a == "@group" {
                // The first tab group's id.
                let g = w.browser.tab_groups.borrow().first().map(|g| g.id.clone());
                g.unwrap_or_default()
            } else {
                a.to_string()
            };
            let _ = gtk::prelude::WidgetExt::activate_action(
                &w.window,
                &format!("win.{name}"),
                Some(&gtk::prelude::ToVariant::to_variant(&a)),
            );
        }
        // `look:WHAT ARG`: the space on screen's look, as the Colour…
        // picker sets it (Tests/space_gradient.py chooses through the
        // bench). colour N, preset N, custom, none, strength NAME,
        // angle DEGREES, grain on|off.
        "look" => {
            use crate::space_gradient::{SpaceLookChoice, SpaceStrength};
            let (what, a) = arg.split_once(' ').unwrap_or((&arg, ""));
            let id = w.browser.space.borrow().clone();
            match what {
                "colour" => w
                    .browser
                    .choose_look(&id, SpaceLookChoice::Colour(a.parse().unwrap_or(0))),
                "preset" => w
                    .browser
                    .choose_look(&id, SpaceLookChoice::Preset(a.parse().unwrap_or(0))),
                "custom" => w.browser.choose_look(&id, SpaceLookChoice::Custom),
                "none" => w.browser.choose_look(&id, SpaceLookChoice::None),
                "strength" => w.browser.set_space_strength(
                    &id,
                    SpaceStrength::from_text(a).unwrap_or(SpaceStrength::Subtle),
                ),
                "angle" => {
                    let angle = a.parse().unwrap_or(crate::space_gradient::DEFAULT_ANGLE);
                    w.browser.edit_gradient(&id, |g| g.angle = angle);
                }
                "grain" => {
                    let on = a != "off";
                    w.browser.edit_gradient(&id, |g| g.grain = on);
                }
                "picker" => crate::space_gradient::show_picker(&w.browser),
                _ => {}
            }
        }
        // `export:PATH`: File › Export Spaces… without its dialog, as
        // Bench's own step does, and the line it says.
        "export" => {
            let said = w.browser.export_spaces_to(std::path::Path::new(&arg));
            w.browser
                .announce_file(&said, Some(std::path::PathBuf::from(&arg)));
        }
        // `space:Name`: a new space, as New Space… makes one.
        "space" => {
            w.browser.add_space(&arg, true);
        }
        // `decor:LAYOUT`: the desktop's button layout (gtk-decoration-layout).
        "decor" => {
            if let Some(s) = gtk::Settings::default() {
                s.set_gtk_decoration_layout(Some(&arg));
            }
        }
        "launcher" => {
            if let Some(app) = w.window.application() {
                app.activate_action("launcher", None);
            }
        }
        // `swipe:WHAT`: the swipe between spaces, driven as the trackpad
        // drives it (upstream's bench "spacestroke"): begin, move N,
        // end, cancel, notch N, go N.
        "swipe" => {
            let (what, a) = arg.split_once(' ').unwrap_or((&arg, ""));
            let me = crate::space_swipe::shared();
            me.start(&w.browser);
            let n: f64 = a.parse().unwrap_or(0.0);
            match what {
                "begin" => me.began(),
                "move" => {
                    me.moved_along(n);
                }
                "end" => me.ended(false),
                "cancel" => me.ended(true),
                "notch" => {
                    me.notch(n, &w.browser);
                }
                "go" => {
                    me.go(n as i32, &w.browser);
                }
                _ => {}
            }
        }
        // `switcher:step|back|move DIR|finish`: ⌃Tab's grid, driven without
        // a keyboard, so what it animates can be timed. The step after it
        // follows at once.
        "switcher" => {
            let (what, a) = arg.split_once(' ').unwrap_or((&arg, ""));
            match what {
                "step" => w.browser.recent_step(false),
                "back" => w.browser.recent_step(true),
                "move" => {
                    use crate::tab_switcher::Direction;
                    let dir = match a {
                        "left" => Direction::Left,
                        "up" => Direction::Up,
                        "down" => Direction::Down,
                        _ => Direction::Right,
                    };
                    w.browser.switcher.borrow_mut().move_by(dir);
                    w.browser.tell(crate::browser::Event::Switcher);
                }
                "finish" => w.browser.recent_finish(),
                _ => {}
            }
            delay = 0.0;
        }
        // `profile:NAME`: a profile made, as Settings › New Profile… would
        // (for checking profiles in one window, which needs two).
        "profile" => {
            crate::profiles::add(&arg, None);
        }
        _ => {}
    }
    gtk::glib::timeout_add_local_once(std::time::Duration::from_secs_f64(delay), move || {
        run_steps(w, steps, i + 1)
    });
}

pub fn shot(window: &gtk::ApplicationWindow, path: &str) {
    shot_any(window.upcast_ref(), path);
}

/// Draws a window into a PNG (for headless checks).
pub fn shot_any(window: &gtk::Window, path: &str) {
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let (w, h) = (window.width(), window.height());
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let Some(node) = snapshot.to_node() else {
        eprintln!("search: shot {path}: nothing drawn");
        return;
    };
    let Some(native) = window.native() else {
        eprintln!("search: shot {path}: no native");
        return;
    };
    let Some(renderer) = native.renderer() else {
        eprintln!("search: shot {path}: no renderer");
        return;
    };
    let texture = renderer.render_texture(&node, None);
    if let Err(e) = texture.save_to_png(path) {
        eprintln!("search: shot {path} not saved: {e}");
    }
}
