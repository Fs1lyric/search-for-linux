//! Showing a file in the file manager, where the Mac has
//! NSWorkspace.activateFileViewerSelecting (Browser.announce's saved file,
//! Fetching's downloads).

/// The file picked out in the file manager: org.freedesktop.FileManager1's
/// ShowItems, which every Linux file manager answers; its folder opened with
/// the desktop's handler if none does.
pub fn show_in_files(file: &std::path::Path) {
    use gtk::gio::prelude::*;
    let uri = gtk::gio::File::for_path(file).uri().to_string();
    if dbus_show_items(&uri).is_ok() {
        return;
    }
    if let Some(folder) = file.parent() {
        let _ = gtk::gio::AppInfo::launch_default_for_uri(
            &gtk::gio::File::for_path(folder).uri(),
            gtk::gio::AppLaunchContext::NONE,
        );
    }
}

fn dbus_show_items(uri: &str) -> Result<(), gtk::glib::Error> {
    use gtk::gio::prelude::*;
    let bus = gtk::gio::bus_get_sync(gtk::gio::BusType::Session, gtk::gio::Cancellable::NONE)?;
    bus.call_sync(
        Some("org.freedesktop.FileManager1"),
        "/org/freedesktop/FileManager1",
        "org.freedesktop.FileManager1",
        "ShowItems",
        Some(&(vec![uri.to_string()], "").to_variant()),
        None,
        gtk::gio::DBusCallFlags::NONE,
        2000,
        gtk::gio::Cancellable::NONE,
    )
    .map(|_| ())
}

/// The same, under the name Loot.swift's Show in Finder calls it
/// (Fetching's downloads). One way of showing a file, two callers.
pub fn reveal(path: &std::path::Path) {
    show_in_files(path);
}
