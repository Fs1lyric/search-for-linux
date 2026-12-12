//! Showing a file in the file manager, where the Mac has
//! NSWorkspace.activateFileViewerSelecting (Browser.announce's saved file,
//! Fetching's downloads).

/// The file picked out in the file manager: org.freedesktop.FileManager1's
/// ShowItems, which every Linux file manager answers; its folder opened with
/// the desktop's handler if none does.
pub fn show_in_files(file: &std::path::Path) {
    use gtk::gio::prelude::*;
    let uri = gtk::gio::File::for_path(file).uri().to_string();
    let folder = file
        .parent()
        .map(|f| gtk::gio::File::for_path(f).uri().to_string());
    // Asked without waiting: the file manager may have to be started
    // first, and a window waiting on it is one Hyprland calls not
    // responding.
    let fallback = move || {
        if let Some(folder) = &folder {
            let _ =
                gtk::gio::AppInfo::launch_default_for_uri(folder, gtk::gio::AppLaunchContext::NONE);
        }
    };
    let Ok(bus) = gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE)
    else {
        return fallback();
    };
    bus.call(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
        "ShowItems",
        Some(&(vec![uri], "").to_variant()),
        None,
        gtk::gio::DBusCallFlags::NONE,
        10_000,
        gtk::gio::Cancellable::NONE,
        move |answer| {
            if answer.is_err() {
                fallback();
            }
        },
    );
}

/// The same, under the name Loot.swift's Show in Finder calls it
/// (Fetching's downloads). One way of showing a file, two callers.
pub fn reveal(path: &std::path::Path) {
    show_in_files(path);
}
