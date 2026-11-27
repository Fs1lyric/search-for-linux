//! NSWorkspace.activateFileViewerSelecting → the freedesktop file manager's
//! ShowItems over D-Bus; with none answering, the folder opens instead.

use gtk::gio;
use gtk::gio::prelude::*;

pub fn reveal(path: &std::path::Path) {
    let uri = gio::File::for_path(path).uri().to_string();
    let parent = path
        .parent()
        .map(|p| gio::File::for_path(p).uri().to_string());
    gio::bus_get(
        gio::BusType::Session,
        None::<&gio::Cancellable>,
        move |bus| {
            let Ok(bus) = bus else {
                return open_folder(parent);
            };
            let args = (vec![uri], String::new()).into();
            bus.call(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                "org.freedesktop.FileManager1",
                "ShowItems",
                Some(&args),
                None,
                gio::DBusCallFlags::NONE,
                2000,
                None::<&gio::Cancellable>,
                move |r| {
                    if r.is_err() {
                        open_folder(parent)
                    }
                },
            );
        },
    );
}

fn open_folder(uri: Option<String>) {
    if let Some(uri) = uri {
        let _ = gio::AppInfo::launch_default_for_uri(&uri, None::<&gio::AppLaunchContext>);
    }
}
