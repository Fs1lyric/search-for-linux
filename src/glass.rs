//! Port of Glass.swift: the window as glass, as Arc and Zen have it: the
//! ground the page's card and the column sit on lets what is behind the
//! window through, blurred, under a tint and a grain. Only for whoever turns
//! it on (Settings › Appearance › Window › Glass); off, the window is as
//! opaque as it always was.
//!
//! Linux: the blur is the compositor's (Hyprland's `blur` decoration, KDE's
//! blur effect); this side makes the ground see-through, tinted, grained.
//! Liquid Glass (macOS 26's) has no Linux material: Liquid reads as Frosted.

use gtk::prelude::*;

/// The colour at Transparency nought: as much as there can be and the window
/// still reads as glass rather than as a painted one.
pub const MOST_TINT: f64 = 0.31;
/// Grain at one.
pub const MOST_GRAIN: f64 = 0.113;

/// How much of the tint lies on the glass, for Transparency `clear`.
pub fn tint(clear: f64) -> f64 {
    (1.0 - clear.clamp(0.0, 1.0)) * MOST_TINT
}

/// The grain tile: 64×64 of noise as strong as Grain says (`grain` ×
/// MOST_GRAIN of opacity, GTK's CSS having no opacity per layer), written
/// once per strength to the cache.
fn grain_tile(grain: f64) -> Option<std::path::PathBuf> {
    let alpha = (grain.clamp(0.0, 1.0) * MOST_GRAIN * 255.0).round() as u8;
    let path = crate::store::cache_folder().join(format!("grain-{alpha}.png"));
    if path.exists() {
        return Some(path);
    }
    let n = 64usize;
    let mut seed: u32 = 0x9E37_79B9;
    let mut data = Vec::with_capacity(n * n * 4);
    for _ in 0..n * n {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let v = (seed & 0xFF) as u8;
        data.extend_from_slice(&[v, v, v, alpha]);
    }
    let bytes = gtk::glib::Bytes::from_owned(data);
    let tex = gtk::gdk::MemoryTexture::new(
        n as i32,
        n as i32,
        gtk::gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        n * 4,
    );
    let _ = std::fs::create_dir_all(crate::store::cache_folder());
    tex.save_to_png(&path).ok()?;
    Some(path)
}

/// The stylesheet glass adds while it is on: the window clear, the ground
/// the tint, the column and bars without their own ground.
pub fn css(on: bool, clear: f64, grain: f64) -> String {
    if !on {
        return String::new();
    }
    let grain = match (grain > 0.0).then(|| grain_tile(grain)).flatten() {
        Some(p) => format!(
            "background-image: url(\"file://{}\"); background-repeat: repeat;",
            p.display()
        ),
        None => String::new(),
    };
    format!(
        "window.search.glassy {{ background-color: alpha(@search_frame, {t:.3}); {grain} }}\n\
         window.search.glassy .side, window.search.glassy .tab-bar {{ background: transparent; }}\n\
         window.search.glassy .fold-column {{ background: @search_frame; }}\n",
        t = tint(clear).max(0.02),
    )
}

/// The window wears glass while the setting says so.
pub fn attach(window: &gtk::ApplicationWindow) {
    let set = {
        let window = window.clone();
        move || {
            if crate::prefs::with(|p| p.glass()) {
                window.add_css_class("glassy");
            } else {
                window.remove_css_class("glassy");
            }
        }
    };
    set();
    crate::prefs::watch(move |k| {
        if k.starts_with("window.glass") {
            set();
            crate::style::apply();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparency_takes_the_colour_off() {
        assert!((tint(0.0) - MOST_TINT).abs() < 1e-9);
        assert_eq!(tint(1.0), 0.0);
        assert!((tint(0.5) - MOST_TINT / 2.0).abs() < 1e-9);
    }

    #[test]
    fn off_adds_nothing() {
        assert!(css(false, 0.5, 0.2).is_empty());
    }
}
