//! Port of HomeTheme.swift: a painted background behind the blank tab. Off
//! unless asked for. The ten wall paintings live in home_walls.rs and the
//! sticker packs in home_stickers.rs, as upstream splits them.
//!
//! Upstream paints into a SwiftUI Canvas and keeps the render as an
//! NSImage; here the same drawing is done with cairo into an image surface,
//! kept the same way (one theme, one size, one look at a time), and shown
//! by a GtkDrawingArea behind the blank page. Nothing runs on a timer or
//! per frame: the surface is made when the theme, its settings, the size or
//! the look is new.
//!
//! The chosen picture is a copy kept inside Search's own folder, so moving
//! or deleting the original never leaves the blank tab bare.

use gtk::cairo;
use serde::{Deserialize, Serialize};

/// A fraction of the canvas, as upstream's coordinates are.
pub type Rgb = (f64, f64, f64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    #[default]
    Off,
    OpenRoad,
    DesertHighway,
    CoastalCliffs,
    MountainLake,
    RiceTerraces,
    NorthernLights,
    SaturnRise,
    Moonscape,
    CityAtNight,
    MonsoonForest,
    Stickers,
    Solid,
    Gradient,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Family {
    #[default]
    Off,
    Wall,
    Stickers,
    Solid,
    Gradient,
    Image,
}

impl Family {
    pub const ALL: &'static [Family] = &[
        Family::Off,
        Family::Wall,
        Family::Stickers,
        Family::Solid,
        Family::Gradient,
        Family::Image,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Family::Off => "off",
            Family::Wall => "wall",
            Family::Stickers => "stickers",
            Family::Solid => "solid",
            Family::Gradient => "gradient",
            Family::Image => "image",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Family> {
        Family::ALL.iter().copied().find(|f| f.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            Family::Off => "Off",
            Family::Wall => "Wall painting",
            Family::Stickers => "Stickers",
            Family::Solid => "Solid colour",
            Family::Gradient => "Gradient",
            Family::Image => "Image",
        }
    }

    /// What choosing the family alone puts on the wall.
    pub fn first(self) -> Theme {
        match self {
            Family::Off => Theme::Off,
            Family::Wall => Theme::OpenRoad,
            Family::Stickers => Theme::Stickers,
            Family::Solid => Theme::Solid,
            Family::Gradient => Theme::Gradient,
            Family::Image => Theme::Custom,
        }
    }
}

impl Theme {
    pub const ALL: &'static [Theme] = &[
        Theme::Off,
        Theme::OpenRoad,
        Theme::DesertHighway,
        Theme::CoastalCliffs,
        Theme::MountainLake,
        Theme::RiceTerraces,
        Theme::NorthernLights,
        Theme::SaturnRise,
        Theme::Moonscape,
        Theme::CityAtNight,
        Theme::MonsoonForest,
        Theme::Stickers,
        Theme::Solid,
        Theme::Gradient,
        Theme::Custom,
    ];

    /// The ten wall paintings (the first family).
    pub const WALLS: &'static [Theme] = &[
        Theme::OpenRoad,
        Theme::DesertHighway,
        Theme::CoastalCliffs,
        Theme::MountainLake,
        Theme::RiceTerraces,
        Theme::NorthernLights,
        Theme::SaturnRise,
        Theme::Moonscape,
        Theme::CityAtNight,
        Theme::MonsoonForest,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            Theme::Off => "off",
            Theme::OpenRoad => "openRoad",
            Theme::DesertHighway => "desertHighway",
            Theme::CoastalCliffs => "coastalCliffs",
            Theme::MountainLake => "mountainLake",
            Theme::RiceTerraces => "riceTerraces",
            Theme::NorthernLights => "northernLights",
            Theme::SaturnRise => "saturnRise",
            Theme::Moonscape => "moonscape",
            Theme::CityAtNight => "cityAtNight",
            Theme::MonsoonForest => "monsoonForest",
            Theme::Stickers => "stickers",
            Theme::Solid => "solid",
            Theme::Gradient => "gradient",
            Theme::Custom => "custom",
        }
    }

    /// Reads a stored name (upstream's `stored`).
    pub fn from_raw(raw: &str) -> Option<Theme> {
        Theme::ALL.iter().copied().find(|t| t.raw() == raw)
    }

    pub fn family(self) -> Family {
        match self {
            Theme::Off => Family::Off,
            Theme::Stickers => Family::Stickers,
            Theme::Solid => Family::Solid,
            Theme::Gradient => Family::Gradient,
            Theme::Custom => Family::Image,
            _ => Family::Wall,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Theme::Off => "Off",
            Theme::OpenRoad => "Open Road",
            Theme::DesertHighway => "Desert Highway",
            Theme::CoastalCliffs => "Coastal Cliffs",
            Theme::MountainLake => "Mountain Lake",
            Theme::RiceTerraces => "Rice Terraces",
            Theme::NorthernLights => "Northern Lights",
            Theme::SaturnRise => "Saturn Rise",
            Theme::Moonscape => "Moonscape",
            Theme::CityAtNight => "City at Night",
            Theme::MonsoonForest => "Monsoon Forest",
            Theme::Stickers => "Stickers",
            Theme::Solid => "Solid colour",
            Theme::Gradient => "Gradient",
            Theme::Custom => "Image",
        }
    }

    /// The four night scenes, kept brighter in the dark look (Pen.night).
    pub fn is_night(self) -> bool {
        matches!(
            self,
            Theme::NorthernLights | Theme::SaturnRise | Theme::Moonscape | Theme::CityAtNight
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum StickerPack {
    #[default]
    #[serde(rename = "space")]
    Space,
    #[serde(rename = "roadTrip")]
    RoadTrip,
    #[serde(rename = "ocean")]
    Ocean,
    #[serde(rename = "jungle")]
    Jungle,
    #[serde(rename = "streetFood")]
    StreetFood,
    #[serde(rename = "retroTech")]
    RetroTech,
    #[serde(rename = "weather")]
    Weather,
    #[serde(rename = "music")]
    Music,
    #[serde(rename = "wonders")]
    Wonders,
    #[serde(rename = "search")]
    Search,
}

impl StickerPack {
    pub const ALL: &'static [StickerPack] = &[
        StickerPack::Space,
        StickerPack::RoadTrip,
        StickerPack::Ocean,
        StickerPack::Jungle,
        StickerPack::StreetFood,
        StickerPack::RetroTech,
        StickerPack::Weather,
        StickerPack::Music,
        StickerPack::Wonders,
        StickerPack::Search,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            StickerPack::Space => "space",
            StickerPack::RoadTrip => "roadTrip",
            StickerPack::Ocean => "ocean",
            StickerPack::Jungle => "jungle",
            StickerPack::StreetFood => "streetFood",
            StickerPack::RetroTech => "retroTech",
            StickerPack::Weather => "weather",
            StickerPack::Music => "music",
            StickerPack::Wonders => "wonders",
            StickerPack::Search => "search",
        }
    }

    pub fn from_raw(raw: &str) -> Option<StickerPack> {
        StickerPack::ALL.iter().copied().find(|p| p.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            StickerPack::Space => "Space",
            StickerPack::RoadTrip => "Road Trip",
            StickerPack::Ocean => "Ocean",
            StickerPack::Jungle => "Jungle",
            StickerPack::StreetFood => "Street Food",
            StickerPack::RetroTech => "Retro Tech",
            StickerPack::Weather => "Weather",
            StickerPack::Music => "Music",
            StickerPack::Wonders => "Wonders",
            StickerPack::Search => "Search",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GradientPreset {
    Dusk,
    Sea,
    Peach,
    Mint,
    Mono,
}

impl GradientPreset {
    pub const ALL: &'static [GradientPreset] = &[
        GradientPreset::Dusk,
        GradientPreset::Sea,
        GradientPreset::Peach,
        GradientPreset::Mint,
        GradientPreset::Mono,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            GradientPreset::Dusk => "dusk",
            GradientPreset::Sea => "sea",
            GradientPreset::Peach => "peach",
            GradientPreset::Mint => "mint",
            GradientPreset::Mono => "mono",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            GradientPreset::Dusk => "Dusk",
            GradientPreset::Sea => "Sea",
            GradientPreset::Peach => "Peach",
            GradientPreset::Mint => "Mint",
            GradientPreset::Mono => "Mono",
        }
    }

    /// From, to, and the angle in degrees.
    pub fn colours(self) -> (&'static str, &'static str, f64) {
        match self {
            GradientPreset::Dusk => ("#E9B8A0", "#8E86B8", 150.0),
            GradientPreset::Sea => ("#BFE0DC", "#5E8FA8", 160.0),
            GradientPreset::Peach => ("#FBE0C8", "#F0A58F", 135.0),
            GradientPreset::Mint => ("#DDF0DC", "#8FC7AA", 140.0),
            GradientPreset::Mono => ("#F1EFEB", "#B9B5AE", 90.0),
        }
    }
}

/// What the sliders and pickers on the Themes page set, kept as one line of
/// JSON in the settings so a new knob never needs a new key. Tolerant: a
/// line from another build with fewer or more knobs is read as far as it
/// goes, and the rest is the default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// 0...1: how far the theme is blended from the plain ground.
    pub intensity: f64,
    /// 0...1: how many stickers.
    pub density: f64,
    /// 0...1: how big a sticker is.
    pub scale: f64,
    pub pack: StickerPack,
    pub solid: String,
    #[serde(rename = "gradientA")]
    pub gradient_a: String,
    #[serde(rename = "gradientB")]
    pub gradient_b: String,
    pub angle: f64,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning {
            intensity: 1.0,
            density: 0.5,
            scale: 0.5,
            pack: StickerPack::Space,
            solid: "#E8DFD0".into(),
            gradient_a: "#E9B8A0".into(),
            gradient_b: "#8E86B8".into(),
            angle: 150.0,
        }
    }
}

impl Eq for Tuning {}

impl std::hash::Hash for Tuning {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.intensity.to_bits().hash(h);
        self.density.to_bits().hash(h);
        self.scale.to_bits().hash(h);
        self.pack.hash(h);
        self.solid.hash(h);
        self.gradient_a.hash(h);
        self.gradient_b.hash(h);
        self.angle.to_bits().hash(h);
    }
}

impl Tuning {
    pub fn read(text: &str) -> Option<Tuning> {
        serde_json::from_str(text).ok()
    }

    /// As it is written down: the keys in order, as upstream's
    /// `.sortedKeys` has them.
    pub fn text(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }
}

/// "#RRGGBB"; anything else is a mid grey rather than a crash.
pub fn channels(hex: &str) -> Rgb {
    let digits = hex.strip_prefix('#').unwrap_or(hex);
    if digits.len() != 6 {
        return (0.53, 0.53, 0.53);
    }
    match u32::from_str_radix(digits, 16) {
        Ok(n) => (
            ((n >> 16) & 255) as f64 / 255.0,
            ((n >> 8) & 255) as f64 / 255.0,
            (n & 255) as f64 / 255.0,
        ),
        Err(_) => (0.53, 0.53, 0.53),
    }
}

/// A colour written as the settings hold one.
pub fn hex(c: Rgb) -> String {
    format!(
        "#{:02X}{:02X}{:02X}",
        (c.0 * 255.0).round() as u8,
        (c.1 * 255.0).round() as u8,
        (c.2 * 255.0).round() as u8
    )
}

/// A fixed number from a name (FNV-1a), so a wall is the same on every
/// render.
pub fn seed(name: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        h = (h ^ byte as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Turns a pigment into a colour for the light or dark look. Dark walls are
/// the same pigments taken down; a night scene is kept brighter there. In
/// the light look a night scene is only lifted a touch.
#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub dark: bool,
    pub night: bool,
}

impl Pen {
    pub fn new(dark: bool) -> Pen {
        Pen { dark, night: false }
    }

    pub fn night(dark: bool, night: bool) -> Pen {
        Pen { dark, night }
    }

    /// The colour with its alpha, as upstream's `callAsFunction`.
    pub fn of(&self, c: Rgb, alpha: f64) -> (f64, f64, f64, f64) {
        let mut c = c;
        if self.night && !self.dark {
            c = (c.0 * 0.9 + 0.08, c.1 * 0.9 + 0.08, c.2 * 0.9 + 0.08);
        }
        let k = if self.dark {
            if self.night { 0.8 } else { 0.42 }
        } else {
            1.0
        };
        (c.0 * k, c.1 * k, c.2 * k, alpha)
    }
}

/// A small generator with a fixed seed, so a wall is the same wall on every
/// render: upstream's `Seeded` (xorshift64), word for word. How a word
/// becomes a number in a range is this port's own — Swift's
/// `random(in:using:)` is not written down — so a scatter is the same
/// scatter on every render here, though not the same one as on the Mac.
#[derive(Clone, Copy, Debug)]
pub struct Seeded {
    pub state: u64,
}

impl Seeded {
    pub fn new(seed: u64) -> Seeded {
        Seeded {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    pub fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }

    /// A number in 0..1.
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A number in the given range, as upstream's `rand`.
    pub fn in_range(&mut self, from: f64, to: f64) -> f64 {
        from + self.unit() * (to - from)
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }
}

// MARK: - the kept copy of a chosen picture

/// Where a chosen image is kept: a copy, so moving or deleting the original
/// never leaves the home screen bare.
pub fn folder() -> std::path::PathBuf {
    crate::store::folder().join("Theme")
}

/// Copies a picture into the theme folder and returns where it went. None
/// when it can't be copied; the caller then keeps what it had.
pub fn keep(source: &std::path::Path) -> Option<String> {
    let folder = folder();
    // The kept copy chosen again: removing the old one would delete it.
    if source.starts_with(&folder) {
        return Some(source.to_string_lossy().to_string());
    }
    std::fs::create_dir_all(&folder).ok()?;
    let end = source
        .extension()
        .map(|e| e.to_string_lossy().to_string())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "img".into());
    let target = folder.join(format!("home.{end}"));
    // One picture at a time: the old one goes, so none pile up.
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("home.") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    std::fs::copy(source, &target).ok()?;
    Some(target.to_string_lossy().to_string())
}

/// Drops the kept copy, if any.
pub fn forget(path: Option<&str>) {
    let folder = folder();
    if let Some(path) = path
        && std::path::Path::new(path).starts_with(&folder)
    {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether the chosen picture can be read; a missing one is Off.
pub fn load(path: Option<&str>) -> Option<gtk::gdk_pixbuf::Pixbuf> {
    let path = path.filter(|p| !p.is_empty())?;
    std::fs::metadata(path).ok()?;
    gtk::gdk_pixbuf::Pixbuf::from_file(path).ok()
}

/// Asks for a picture and hands back where the copy went; nothing happens
/// when it is cancelled or can't be copied. Upstream runs NSOpenPanel and
/// returns; GTK's dialog answers later, so the answer comes as a call.
pub fn choose(parent: Option<&gtk::Window>, then: impl Fn(String) + 'static) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Pictures"));
    filter.add_mime_type("image/*");
    let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder()
        .title("Choose Image")
        .accept_label("Choose")
        .filters(&filters)
        .default_filter(&filter)
        .build();
    dialog.open(parent, gtk::gio::Cancellable::NONE, move |answer| {
        let Ok(file) = answer else { return };
        use gtk::gio::prelude::FileExt;
        let Some(path) = file.path() else { return };
        if let Some(kept) = keep(&path) {
            then(kept);
        }
    });
}

// MARK: - what the settings hold

/// The theme on the wall now.
pub fn theme() -> Theme {
    Theme::from_raw(&crate::prefs::with(|p| p.home_theme_raw())).unwrap_or(Theme::Off)
}

pub fn set_theme(t: Theme) {
    crate::prefs::with(|p| p.set_home_theme_raw(t.raw()));
}

pub fn tuning() -> Tuning {
    Tuning::read(&crate::prefs::with(|p| p.home_tuning_raw())).unwrap_or_default()
}

pub fn set_tuning(t: &Tuning) {
    crate::prefs::with(|p| p.set_home_tuning_raw(&t.text()));
}

/// Today's wall: the chosen one, or with Shuffle the family's pick for this
/// date (the day number steps through the family, so no two days in a row
/// are the same). A date check, not a timer.
pub fn today(theme: Theme, tuning: &Tuning, shuffle: bool, thumbnail: bool) -> (Theme, Tuning) {
    if !shuffle || thumbnail || !(theme == Theme::Stickers || theme.family() == Family::Wall) {
        return (theme, tuning.clone());
    }
    let day = days_since_epoch() as usize;
    if theme == Theme::Stickers {
        let mut t = tuning.clone();
        t.pack = StickerPack::ALL[day % StickerPack::ALL.len()];
        return (theme, t);
    }
    (Theme::WALLS[day % Theme::WALLS.len()], tuning.clone())
}

/// The day number, as upstream's `ordinality(of: .day, in: .era)` is: one
/// number a day, which is all the shuffle asks of it.
fn days_since_epoch() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

// MARK: - painting

/// The window's ground in the given look, as the render blends toward it.
pub fn ground(dark: bool) -> Rgb {
    if dark {
        (0.11, 0.11, 0.11)
    } else {
        (1.0, 1.0, 1.0)
    }
}

/// Upstream's `HomeBackground.paint`: the theme into the canvas.
pub fn paint(theme: Theme, t: &Tuning, cr: &cairo::Context, w: f64, h: f64, dark: bool) {
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let pen = Pen::new(dark);
    match theme {
        Theme::Stickers => crate::home_stickers::paint(cr, w, h, t, dark),
        Theme::Solid => {
            set(cr, pen.of(channels(&t.solid), 1.0));
            let _ = cr.paint();
        }
        Theme::Gradient => {
            let a = t.angle * std::f64::consts::PI / 180.0;
            let (dx, dy) = (a.cos(), a.sin());
            let half = ((w * dx).abs() + (h * dy).abs()) / 2.0;
            let (mx, my) = (w / 2.0, h / 2.0);
            let g = cairo::LinearGradient::new(
                mx - dx * half,
                my - dy * half,
                mx + dx * half,
                my + dy * half,
            );
            let a0 = pen.of(channels(&t.gradient_a), 1.0);
            let b0 = pen.of(channels(&t.gradient_b), 1.0);
            g.add_color_stop_rgba(0.0, a0.0, a0.1, a0.2, a0.3);
            g.add_color_stop_rgba(1.0, b0.0, b0.1, b0.2, b0.3);
            let _ = cr.set_source(&g);
            let _ = cr.paint();
        }
        Theme::Off | Theme::Custom => {}
        wall => crate::home_walls::paint(wall, cr, w, h, dark),
    }
    // Intensity: the theme blended toward the plain ground.
    if t.intensity < 0.999 {
        let g = ground(dark);
        set(cr, (g.0, g.1, g.2, 1.0 - t.intensity.max(0.0)));
        let _ = cr.paint();
    }
}

/// One colour on the context, alpha and all.
pub fn set(cr: &cairo::Context, c: (f64, f64, f64, f64)) {
    cr.set_source_rgba(c.0, c.1, c.2, c.3);
}

/// A preview is painted as a full-size window would be and shrunk to fit
/// (so stickers are in proportion, not a cropped corner).
pub const REFERENCE: f64 = 480.0;

/// Renders a theme once into a surface and remembers it, as upstream's
/// HomeRender does: only a handful are kept, since a full-window surface is
/// megabytes.
fn image(theme: Theme, t: &Tuning, w: i32, h: i32, dark: bool) -> Option<cairo::ImageSurface> {
    type Key = (Theme, String, i32, i32, bool);
    thread_local! {
        static MADE: std::cell::RefCell<Vec<(Key, cairo::ImageSurface)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    if w < 1 || h < 1 {
        return None;
    }
    let key: Key = (theme, t.text(), w, h, dark);
    if let Some(found) = MADE.with(|m| {
        m.borrow()
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, s)| s.clone())
    }) {
        return Some(found);
    }
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        let g = ground(dark);
        cr.set_source_rgb(g.0, g.1, g.2);
        let _ = cr.paint();
        paint(theme, t, &cr, w as f64, h as f64, dark);
    }
    MADE.with(|m| {
        let mut m = m.borrow_mut();
        // Older sizes and themes go first.
        if m.len() >= 4 {
            m.remove(0);
        }
        m.push((key, surface.clone()));
    });
    Some(surface)
}

/// Up to the next 64 points, so a window being dragged wider makes one
/// surface per step and not one per pixel.
fn rounded(size: f64) -> i32 {
    ((size / 64.0).ceil() * 64.0) as i32
}

/// The background behind the blank page: the theme as it stands, redrawn
/// when the page changes size, the look changes or a theme is chosen.
pub fn background() -> gtk::Widget {
    use gtk::prelude::*;
    let area = gtk::DrawingArea::new();
    area.add_css_class("home-background");
    area.set_can_target(false);
    area.set_draw_func(|area, cr, width, height| {
        if width < 1 || height < 1 {
            return;
        }
        let dark = crate::style::dark();
        let shuffle = crate::prefs::with(|p| p.home_shuffle());
        let (theme, t) = today(theme(), &tuning(), shuffle, false);
        let _ = area;
        match theme {
            Theme::Off => {}
            Theme::Custom => {
                let path = crate::prefs::with(|p| p.home_theme_image());
                if let Some(picture) = load(path.as_deref()) {
                    draw_filling(cr, &picture, width as f64, height as f64);
                    let g = ground(dark);
                    set(cr, (g.0, g.1, g.2, 1.0 - t.intensity));
                    let _ = cr.paint();
                }
            }
            theme => {
                let (w, h) = (rounded(width as f64), rounded(height as f64));
                if let Some(made) = image(theme, &t, w, h, dark) {
                    let _ = cr.save();
                    cr.scale(width as f64 / w as f64, height as f64 / h as f64);
                    let _ = cr.set_source_surface(&made, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            }
        }
    });
    // The look, the theme and its knobs: any of them and the page is drawn
    // again (upstream redraws when the environment or the prefs change).
    let a = area.clone();
    crate::prefs::watch(move |key| {
        if key.starts_with("home.") || key == "look" {
            a.queue_draw();
        }
    });
    area.upcast()
}

/// A picture as `aspectRatio(contentMode: .fill)` shows one: scaled to
/// cover the page and cropped, never squashed.
fn draw_filling(cr: &cairo::Context, picture: &gtk::gdk_pixbuf::Pixbuf, w: f64, h: f64) {
    let (pw, ph) = (picture.width() as f64, picture.height() as f64);
    if pw < 1.0 || ph < 1.0 {
        return;
    }
    let k = (w / pw).max(h / ph);
    let _ = cr.save();
    cr.rectangle(0.0, 0.0, w, h);
    cr.clip();
    cr.translate((w - pw * k) / 2.0, (h - ph * k) / 2.0);
    cr.scale(k, k);
    use gtk::gdk::prelude::GdkCairoContextExt;
    cr.set_source_pixbuf(picture, 0.0, 0.0);
    let _ = cr.paint();
    let _ = cr.restore();
}

/// A theme drawn small, as a PNG the Themes page can show: upstream's
/// thumbnail, which is painted as a full-size window and shrunk, and at
/// full strength so the families can be told apart.
pub fn thumbnail_png(theme: Theme, t: &Tuning, w: i32, h: i32, dark: bool) -> Option<Vec<u8>> {
    let mut shown = t.clone();
    shown.intensity = 1.0;
    let drawn = (
        REFERENCE as i32,
        (REFERENCE * h as f64 / w.max(1) as f64).round() as i32,
    );
    let big = image(theme, &shown, drawn.0, drawn.1, dark)?;
    let small = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    {
        let cr = cairo::Context::new(&small).ok()?;
        cr.scale(w as f64 / drawn.0 as f64, h as f64 / drawn.1 as f64);
        let _ = cr.set_source_surface(&big, 0.0, 0.0);
        let _ = cr.paint();
    }
    let mut out: Vec<u8> = vec![];
    small.write_to_png(&mut out).ok()?;
    Some(out)
}

/// The same, as a data URI for an `<img>` in the Themes page.
pub fn thumbnail_uri(theme: Theme, t: &Tuning, w: i32, h: i32, dark: bool) -> String {
    match thumbnail_png(theme, t, w, h, dark) {
        Some(png) => format!("data:image/png;base64,{}", base64(&png)),
        None => String::new(),
    }
}

/// A chosen picture drawn small the same way, for the Image family's card.
pub fn picture_uri(path: Option<&str>, w: i32, h: i32) -> Option<String> {
    let picture = load(path)?;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        draw_filling(&cr, &picture, w as f64, h as f64);
    }
    let mut out: Vec<u8> = vec![];
    surface.write_to_png(&mut out).ok()?;
    Some(format!("data:image/png;base64,{}", base64(&out)))
}

/// Base64, as a data URI needs it.
fn base64(bytes: &[u8]) -> String {
    const SET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let b = [
            group[0],
            *group.get(1).unwrap_or(&0),
            *group.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(SET[(n >> 18) as usize & 63] as char);
        out.push(SET[(n >> 12) as usize & 63] as char);
        out.push(if group.len() > 1 {
            SET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if group.len() > 2 {
            SET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every theme belongs to a family, and a family's own first theme
    /// belongs back to it.
    #[test]
    fn families_and_their_themes() {
        assert_eq!(Theme::WALLS.len(), 10);
        for t in Theme::WALLS {
            assert_eq!(t.family(), Family::Wall);
        }
        for f in Family::ALL {
            assert_eq!(f.first().family(), *f);
        }
        assert_eq!(Theme::from_raw("openRoad"), Some(Theme::OpenRoad));
        assert_eq!(Theme::from_raw("nonsense"), None);
    }

    /// The knobs are read as far as a line goes, and the rest is the
    /// default (upstream's tolerant decoder).
    #[test]
    fn a_short_line_of_tuning_is_still_read() {
        let t = Tuning::read(r#"{"density":0.9}"#).expect("read");
        assert_eq!(t.density, 0.9);
        assert_eq!(t.intensity, 1.0, "the rest is the default");
        assert_eq!(t.pack, StickerPack::Space);
        let back = Tuning::read(&t.text()).expect("round trip");
        assert_eq!(back, t);
        // A knob from another build is ignored rather than refused.
        assert!(Tuning::read(r#"{"whatIsThis":3,"scale":0.25}"#).is_some());
        assert_eq!(Tuning::read("not json"), None);
    }

    /// A hex colour, and what isn't one.
    #[test]
    fn colours_are_read_and_written() {
        assert_eq!(channels("#FFFFFF"), (1.0, 1.0, 1.0));
        assert_eq!(channels("#000000"), (0.0, 0.0, 0.0));
        assert_eq!(channels("rubbish"), (0.53, 0.53, 0.53));
        assert_eq!(hex((1.0, 0.0, 0.5)), "#FF0080");
        assert_eq!(hex(channels("#E8DFD0")), "#E8DFD0");
    }

    /// The same seed is the same wall: the generator never wanders.
    #[test]
    fn the_generator_is_the_same_each_time() {
        let mut a = Seeded::new(seed("openRoad"));
        let mut b = Seeded::new(seed("openRoad"));
        for _ in 0..20 {
            assert_eq!(a.next(), b.next());
        }
        let mut c = Seeded::new(seed("moonscape"));
        assert_ne!(a.next(), c.next());
        let mut d = Seeded::new(0);
        assert_ne!(d.next(), 0, "a nought seed is still a generator");
        let mut e = Seeded::new(7);
        for _ in 0..200 {
            let n = e.in_range(0.2, 0.8);
            assert!((0.2..=0.8).contains(&n), "{n}");
        }
    }

    /// Shuffle steps through the family by the day; a thumbnail never
    /// shuffles, and neither does a theme outside the two families.
    #[test]
    fn shuffle_picks_by_the_day() {
        let t = Tuning::default();
        let (theme, _) = today(Theme::OpenRoad, &t, true, false);
        assert_eq!(theme.family(), Family::Wall);
        assert_eq!(today(Theme::OpenRoad, &t, true, true).0, Theme::OpenRoad);
        assert_eq!(today(Theme::OpenRoad, &t, false, false).0, Theme::OpenRoad);
        assert_eq!(today(Theme::Solid, &t, true, false).0, Theme::Solid);
        let (what, tuned) = today(Theme::Stickers, &t, true, false);
        assert_eq!(what, Theme::Stickers);
        assert!(StickerPack::ALL.contains(&tuned.pack));
    }

    /// Base64, as a data URI needs it.
    #[test]
    fn base64_pads_the_last_group() {
        assert_eq!(
            base64(b"any carnal pleasure."),
            "YW55IGNhcm5hbCBwbGVhc3VyZS4="
        );
        assert_eq!(
            base64(b"any carnal pleasure"),
            "YW55IGNhcm5hbCBwbGVhc3VyZQ=="
        );
        assert_eq!(base64(b"abc"), "YWJj");
        assert_eq!(base64(b""), "");
    }

    /// Every theme paints something, and a preview is a PNG.
    #[test]
    fn every_theme_paints() {
        let t = Tuning::default();
        for theme in Theme::ALL {
            for dark in [false, true] {
                let png = thumbnail_png(*theme, &t, 80, 50, dark);
                if *theme == Theme::Off || *theme == Theme::Custom {
                    assert!(png.is_some(), "a plain page is still a surface");
                    continue;
                }
                let png = png.expect("a preview");
                assert!(png.starts_with(&[0x89, b'P', b'N', b'G']), "{:?}", theme);
            }
        }
    }

    /// A picture kept inside Search's own folder is the one shown, and
    /// forgetting it only ever touches that folder.
    #[test]
    fn a_chosen_picture_is_copied_and_forgotten() {
        let scratch = std::env::temp_dir().join(format!("search-theme-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&scratch);
        let outside = scratch.join("picture.png");
        let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 4, 4).unwrap();
        let mut png: Vec<u8> = vec![];
        surface.write_to_png(&mut png).unwrap();
        std::fs::write(&outside, &png).unwrap();
        let kept = keep(&outside).expect("copied");
        assert!(std::path::Path::new(&kept).starts_with(folder()));
        assert!(load(Some(&kept)).is_some());
        // Chosen again from inside the folder: the same file, not deleted.
        assert_eq!(
            keep(std::path::Path::new(&kept)).as_deref(),
            Some(&kept[..])
        );
        assert!(std::path::Path::new(&kept).exists());
        // Forgetting something outside the folder leaves it alone.
        forget(Some(&outside.to_string_lossy()));
        assert!(outside.exists());
        forget(Some(&kept));
        assert!(!std::path::Path::new(&kept).exists());
        let _ = std::fs::remove_dir_all(&scratch);
    }
}
