mod address;
mod app;
mod design;
mod email_typo;
mod browser;
mod engine;
mod fuzzy;
mod history;
mod ids;
mod internal_pages;
mod keyword;
mod local_text;
mod prefs;
mod registrable;
mod session;
mod store;
mod tab;
mod web;
mod window_title;

use gtk::prelude::*;
use webkit6::prelude::*;

fn main() {
    let app = gtk::Application::builder().application_id(app::APP_ID).build();
    app.connect_activate(|app| {
        let web = webkit6::WebView::new();
        web.load_uri("data:text/html,<h1>Search</h1>");
        let win = gtk::ApplicationWindow::builder().application(app).default_width(900).default_height(600).child(&web).build();
        win.present();
        if std::env::var_os("SEARCH_QUIT_AFTER").is_some() {
            let a = app.clone();
            web.connect_load_changed(move |_, e| if e == webkit6::LoadEvent::Finished { println!("LOADED"); a.quit(); });
        }
    });
    app.run();
}
