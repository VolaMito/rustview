//! The look of the whole app, in RustyFiles' design language (notlar\rustyfiles.md): dark and light palettes,
//! sizes, the Windows accent color, the native window's DWM colors and the few widgets every screen shares.
use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Rect, Response, Role, Sense, Shadow, Stroke, StrokeKind, Ui,
    Vec2, Widget, WidgetInfo, pos2, vec2,
};
use crate::lang::Lang;
use std::sync::{Mutex, OnceLock};

/// Corner radius of panels, cards and popups; of buttons, inputs and rows.
pub const R: u8 = 8;
pub const R_SMALL: u8 = 6;
/// Top bar and bottom strip.
pub const BAR: f32 = 40.0;
/// Button height, also the smallest hit target.
pub const HIT: f32 = 32.0;
/// Spacing scale.
pub const XS: f32 = 4.0;
pub const S: f32 = 8.0;
pub const M: f32 = 12.0;
pub const L: f32 = 16.0;
pub const XL: f32 = 24.0;

pub const CHECK: &str = "\u{E73E}";
pub const CHEVRON: &str = "\u{E70D}";

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pal {
    pub dark: bool,
    /// Bars, side panels and the title bar.
    pub window: Color32,
    /// The inset panel behind photos, videos and pages.
    pub content: Color32,
    /// Cards, popups and menus.
    pub card: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub selected: Color32,
    /// Resting fill of secondary buttons and inputs.
    pub control: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub ok: Color32,
}

const fn a(r: u8, g: u8, b: u8, percent: f32) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, (percent * 2.55 + 0.5) as u8)
}

const fn gray(v: u8) -> Color32 {
    Color32::from_rgb(v, v, v)
}

/// The spec's translucent Mica layers as solid colors: no Mica (see `chrome`).
const DARK: Pal = Pal {
    dark: true,
    window: gray(0x20),
    content: gray(0x1A),
    card: gray(0x2C),
    border: a(255, 255, 255, 8.0),
    text: a(255, 255, 255, 94.0),
    text2: a(255, 255, 255, 70.0),
    text3: a(255, 255, 255, 46.0),
    hover: a(255, 255, 255, 6.0),
    pressed: a(255, 255, 255, 10.0),
    selected: a(255, 255, 255, 8.5),
    control: a(255, 255, 255, 6.0),
    accent: Color32::from_rgb(0x60, 0xCD, 0xFF),
    on_accent: Color32::BLACK,
    danger: Color32::from_rgb(0xFF, 0x99, 0xA4),
    ok: Color32::from_rgb(0x6C, 0xCB, 0x5F),
};

const LIGHT: Pal = Pal {
    dark: false,
    window: gray(0xF3),
    content: gray(0xF9),
    // White rather than the spec's #F9F9F9, which would vanish on the content panel.
    card: gray(0xFF),
    border: a(0, 0, 0, 7.0),
    text: a(0, 0, 0, 90.0),
    text2: a(0, 0, 0, 62.0),
    text3: a(0, 0, 0, 45.0),
    hover: a(0, 0, 0, 4.0),
    pressed: a(0, 0, 0, 7.0),
    selected: a(0, 0, 0, 6.0),
    control: a(255, 255, 255, 70.0),
    accent: Color32::from_rgb(0x00, 0x5F, 0xB8),
    on_accent: Color32::WHITE,
    danger: Color32::from_rgb(0xC4, 0x2B, 0x1C),
    ok: Color32::from_rgb(0x0F, 0x7B, 0x0F),
};

/// The palette with the user's accent color.
pub fn of(dark: bool) -> Pal {
    let [d, l] = *ACCENT.get_or_init(|| system_accent().unwrap_or([DARK.accent, LIGHT.accent]));
    if dark { Pal { accent: d, ..DARK } } else { Pal { accent: l, ..LIGHT } }
}

pub fn pal(ui: &Ui) -> Pal {
    of(ui.visuals().dark_mode)
}

static ACCENT: OnceLock<[Color32; 2]> = OnceLock::new();

/// Windows' accent shades (`AccentPalette`: 8 RGBA colors, lightest first); its own apps use Light2 on dark and Dark1 on light.
fn system_accent() -> Option<[Color32; 2]> {
    use windows::Win32::System::Registry::*;
    let mut buf = [0u8; 32];
    let mut len = buf.len() as u32;
    let key = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, windows::core::w!("AccentPalette"), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut len))
    };
    (r.is_ok() && len == 32).then(|| [1, 4].map(|i| Color32::from_rgb(buf[4 * i], buf[4 * i + 1], buf[4 * i + 2])))
}

/// Windows' "Animation effects" (Settings → Accessibility → Visual effects).
fn animations() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut on = windows::core::BOOL(1);
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ok.is_err() || on.as_bool()
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Fonts and both styles; the theme itself is picked every frame from the settings (`App::ui`).
pub fn setup(ctx: &egui::Context) {
    fonts(ctx);
    let time = if animations() { 0.13 } else { 0.0 };
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.style_mut_of(theme, |s| style(s, of(theme == egui::Theme::Dark), time));
    }
}

/// The font files: Windows 11's UI font (one variable file, so semibold costs no second read), else Windows 10's
/// Segoe UI and its semibold; then the icons.
fn read_fonts() -> [Option<Vec<u8>>; 3] {
    let read = |file: &str| std::fs::read(font_file(file)).ok();
    match read("SegUIVar.ttf") {
        Some(f) => [Some(f), None, read("SegoeIcons.ttf")],
        None => [read("segoeui.ttf"), read("seguisb.ttf"), read("SegoeIcons.ttf")],
    }
}

/// A file in Windows' font folder, which follows the Windows folder (not always on C:).
pub fn font_file(name: &str) -> std::path::PathBuf {
    std::path::Path::new(&std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into())).join("Fonts").join(name)
}

/// Windows' Chinese, Japanese and Korean UI fonts, regular and semibold: the file and the face in it.
pub const CJK: [(Lang, [(&str, u32); 2]); 3] = [
    (Lang::Zh, [("msyh.ttc", 1), ("msyhbd.ttc", 1)]),
    (Lang::Ja, [("YuGothM.ttc", 1), ("YuGothB.ttc", 2)]),
    (Lang::Ko, [("malgun.ttf", 0), ("malgunbd.ttf", 0)]),
];

/// A font of Windows mapped into memory, once, for as long as the app runs. The CJK fonts are 12-18 MB each: mapped,
/// only the parts that are used are ever read.
pub fn mapped(name: &'static str) -> Option<&'static [u8]> {
    static MAPS: Mutex<Vec<(&str, Option<&[u8]>)>> = Mutex::new(Vec::new());
    let mut maps = MAPS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, map)) = maps.iter().find(|(n, _)| *n == name) {
        return *map;
    }
    let map = map(&font_file(name));
    maps.push((name, map));
    map
}

fn map(path: &std::path::Path) -> Option<&'static [u8]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY};
    let file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len() as usize;
    unsafe {
        let mapping = CreateFileMappingW(HANDLE(file.as_raw_handle()), None, PAGE_READONLY, 0, 0, None).ok()?;
        // The view keeps the mapping and the file; it is never unmapped, so the slice lives as long as the app.
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let _ = CloseHandle(mapping);
        (!view.Value.is_null()).then(|| std::slice::from_raw_parts(view.Value.cast(), len))
    }
}

static READING: Mutex<Option<std::thread::JoinHandle<[Option<Vec<u8>>; 3]>>> = Mutex::new(None);

/// Starts reading the fonts (~3 ms) at process start, while the window and OpenGL are made, so `setup` need not wait.
pub fn preload() {
    *READING.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::spawn(read_fonts));
}

/// Also run again when the UI language changes: it decides which CJK font comes first.
pub fn fonts(ctx: &egui::Context) {
    use egui::epaint::text::{FontData, FontTweak, VariationCoords};
    let started = READING.lock().unwrap_or_else(|e| e.into_inner()).take();
    let [text, bold, icons] = started.and_then(|t| t.join().ok()).unwrap_or_else(read_fonts).map(|f| f.map(FontData::from_owned));
    let (text, bold) = match (text, bold) {
        // The variable file alone: semibold is the same bytes at weight 600.
        (Some(f), None) => (Some(f.clone()), Some(f.tweak(FontTweak { coords: VariationCoords::new([(b"wght", 600.0)]), ..Default::default() }))),
        pair => pair,
    };
    let mut fonts = egui::FontDefinitions::default();
    let mut fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, data) in [("ui", text), ("ui-semibold", bold), ("icons", icons)] {
        if let Some(data) = data {
            fonts.font_data.insert(name.to_owned(), std::sync::Arc::new(data));
        }
    }
    let [has_ui, semibold, has_icons] = ["ui", "ui-semibold", "icons"].map(|n| fonts.font_data.contains_key(n));
    let has = |n: &str| if n == "ui" { has_ui } else { semibold };
    if has_icons {
        // After the text fonts, so it only fills in the icon glyphs; before the CJK ones, which have others there.
        fallback.push("icons".to_owned());
    }
    // Chinese, Japanese and Korean, for those languages and for file names in any. They share code points drawn
    // differently, so the UI language's own font goes first.
    let mut cjk = CJK;
    cjk.sort_by_key(|(lang, _)| *lang != crate::lang::current());
    let [regular_cjk, bold_cjk] = [0, 1].map(|weight| {
        let face = |(file, index)| Some((file, FontData { index, ..FontData::from_static(mapped(file)?) }));
        cjk.iter().filter_map(|(_, faces)| face(faces[weight])).collect::<Vec<_>>()
    });
    let mut family = |first: &str, cjk: Vec<(&'static str, FontData)>| {
        let mut names: Vec<_> = has(first).then(|| first.to_owned()).into_iter().chain(fallback.iter().cloned()).collect();
        for (file, data) in cjk {
            fonts.font_data.insert(file.to_owned(), std::sync::Arc::new(data));
            names.push(file.to_owned());
        }
        names
    };
    let regular = family("ui", regular_cjk);
    let bold = family(if semibold { "ui-semibold" } else { "ui" }, bold_cjk);
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("semibold".into()), bold);
    ctx.set_fonts(fonts);
}

fn style(s: &mut egui::Style, p: Pal, time: f32) {
    use egui::TextStyle;
    s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
    s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
    s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    s.text_styles.insert(TextStyle::Heading, semibold(20.0));
    s.animation_time = time;
    let sp = &mut s.spacing;
    sp.button_padding = vec2(M, 6.0);
    sp.item_spacing = vec2(S, S);
    sp.interact_size.y = HIT;
    sp.slider_width = 150.0;
    sp.slider_rail_height = 4.0;
    sp.menu_margin = Margin::same(4);
    sp.window_margin = Margin::same(8);
    let v = &mut s.visuals;
    v.dark_mode = p.dark;
    v.panel_fill = p.window;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(R);
    v.menu_corner_radius = CornerRadius::same(R);
    let shadow = Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.dark { 90 } else { 30 }) };
    (v.popup_shadow, v.window_shadow) = (shadow, shadow);
    v.extreme_bg_color = p.content;
    v.faint_bg_color = p.hover;
    v.text_edit_bg_color = Some(p.control);
    v.hyperlink_color = p.accent;
    v.weak_text_color = Some(p.text2);
    v.selection.bg_fill = p.accent.gamma_multiply(0.4);
    v.selection.stroke = Stroke::new(1.0, p.text);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    v.slider_trailing_fill = false;
    v.handle_shape = egui::style::HandleShape::Circle;
    v.window_highlight_topmost = false;
    let w = &mut v.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = CornerRadius::same(R_SMALL);
    for (state, over) in [(&mut w.inactive, Color32::TRANSPARENT), (&mut w.hovered, p.hover), (&mut w.open, p.hover), (&mut w.active, p.pressed)] {
        state.bg_fill = p.control.blend(over);
        state.weak_bg_fill = state.bg_fill;
        state.bg_stroke = Stroke::new(1.0, p.border);
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.corner_radius = CornerRadius::same(R_SMALL);
        state.expansion = 0.0;
    }
    // Focus and presses: an accent outline, as Windows draws around a focused text box.
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
}

/// The native window's caption and border in the theme's colors (the title bar stays Windows' own, with snap layouts).
/// shortcut: no Mica — eframe's glow window would need a transparent framebuffer; try it only on a wgpu move.
pub fn chrome(dark: bool) {
    use windows::Win32::Graphics::Dwm::*;
    let Some(h) = crate::background::window() else { return };
    let p = of(dark);
    // COLORREF is 0x00BBGGRR.
    let rgb = |c: Color32| c.r() as u32 | (c.g() as u32) << 8 | (c.b() as u32) << 16;
    let set = |attr: DWMWINDOWATTRIBUTE, value: u32| unsafe {
        let _ = DwmSetWindowAttribute(h, attr, (&raw const value).cast(), 4);
    };
    set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as u32);
    set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    set(DWMWA_CAPTION_COLOR, rgb(p.window));
    set(DWMWA_TEXT_COLOR, rgb(p.window.blend(p.text)));
    // The window color with the theme's hairline over it: calm, but the edge still shows on a dark desktop.
    set(DWMWA_BORDER_COLOR, rgb(p.window.blend(p.border).blend(p.border)));
}

/// Relative luminance contrast (WCAG 2), `fg` blended over the opaque `bg`.
#[cfg(test)]
fn contrast(fg: Color32, bg: Color32) -> f32 {
    let lum = |c: Color32| {
        let f = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (a, b) = (lum(bg.blend(fg)), lum(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// ---------------------------------------------------------------- shared widgets

pub fn card(p: &Pal) -> Frame {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(R).inner_margin(Margin::symmetric(L as i8, M as i8))
}

/// The inset panel (RustyFiles' content area): rounded, with a hairline border.
pub fn inset(p: &Pal, fill: Color32) -> Frame {
    Frame::new().fill(fill).stroke(Stroke::new(1.0, p.border)).corner_radius(R)
}

/// Rounds off anything drawn past the corners of `rect` (a zoomed photo) and draws the inset border over it.
pub fn round_off(painter: &egui::Painter, rect: Rect, p: &Pal) {
    // Wider than the corner gap (R × (√2 − 1)), painted in the bars' color.
    painter.rect_stroke(rect, R, Stroke::new(4.0, p.window), StrokeKind::Outside);
    painter.rect_stroke(rect, R, Stroke::new(1.0, p.border), StrokeKind::Inside);
}

/// A thin vertical line between groups of buttons.
pub fn divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, pal(ui).border.blend(pal(ui).border));
}

/// Hover fill that eases in and out instead of snapping.
fn hover_fill(ui: &Ui, resp: &Response, idle: Color32, hover: Color32, pressed: Color32) -> Color32 {
    let t = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered() && resp.enabled());
    if resp.is_pointer_button_down_on() { pressed } else { idle.lerp_to_gamma(hover, t) }
}

fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, radius: u8) {
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.expand(1.0), radius + 1, Stroke::new(2.0, pal(ui).accent), StrokeKind::Outside);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one main action of a place: accent fill.
    Primary,
    Secondary,
    /// Toolbar icons: no fill until hovered.
    Ghost,
    /// A pick-one choice: accent when selected.
    Chip(bool),
}

/// The app's button: icon and/or text, 32 px high, its hover easing in.
pub struct Btn<'a> {
    kind: Kind,
    icon: &'a str,
    text: &'a str,
    trail: &'a str,
    name: &'a str,
    size: f32,
    /// Icon size in points; 0 picks 16 (icon only) or 15 (beside text).
    glyph: f32,
    /// The icon and text color of a Ghost button that is "on" (e.g. repeat), instead of the text color.
    tint: Option<Color32>,
}

impl<'a> Btn<'a> {
    pub fn new(kind: Kind, icon: &'a str, text: &'a str) -> Self {
        Self { kind, icon, text, trail: "", name: text, size: HIT, glyph: 0.0, tint: None }
    }
    pub fn primary(icon: &'a str, text: &'a str) -> Self {
        Self::new(Kind::Primary, icon, text)
    }
    pub fn secondary(icon: &'a str, text: &'a str) -> Self {
        Self::new(Kind::Secondary, icon, text)
    }
    /// An icon-only toolbar button; `name` is what screen readers say (and should be its tooltip).
    pub fn icon(icon: &'a str, name: &'a str) -> Self {
        Self { name, ..Self::new(Kind::Ghost, icon, "") }
    }
    /// A small glyph after the text, e.g. the chevron of a button that opens a menu.
    pub fn trail(self, trail: &'a str) -> Self {
        Self { trail, ..self }
    }
    /// Height (and width of an icon-only one).
    pub fn size(self, size: f32) -> Self {
        Self { size, ..self }
    }
    pub fn glyph(self, glyph: f32) -> Self {
        Self { glyph, ..self }
    }
    pub fn tint(self, tint: Option<Color32>) -> Self {
        Self { tint, ..self }
    }
}

impl Widget for Btn<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal(ui);
        let font = FontId::proportional(14.0);
        let icon_font = FontId::proportional(if self.glyph > 0.0 { self.glyph } else if self.text.is_empty() { 16.0 } else { 15.0 });
        let galley = |t: &str, f: &FontId| (!t.is_empty()).then(|| ui.painter().layout_no_wrap(t.to_owned(), f.clone(), Color32::PLACEHOLDER));
        let (icon, text, trail) = (galley(self.icon, &icon_font), galley(self.text, &font), galley(self.trail, &FontId::proportional(10.0)));
        let parts: Vec<_> = [&icon, &text, &trail].into_iter().flatten().collect();
        let inner = parts.iter().map(|g| g.size().x).sum::<f32>() + S * parts.len().saturating_sub(1) as f32;
        let width = if self.text.is_empty() && self.trail.is_empty() { self.size } else { inner + 2.0 * M };
        // Not an exact size: in a justified layout the button fills the column.
        let resp = ui.allocate_response(vec2(width, self.size), Sense::click());
        let rect = resp.rect;
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), self.name));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let on = resp.enabled();
        // egui already fades a disabled widget by half (`disabled_alpha`): text2 under it stays readable, text3 did not.
        let (fill, fg, stroke) = match self.kind {
            Kind::Primary | Kind::Chip(true) if on => {
                let fill = hover_fill(ui, &resp, p.accent, p.accent.gamma_multiply(0.9), p.accent.gamma_multiply(0.8));
                (fill, p.on_accent, Color32::TRANSPARENT)
            }
            Kind::Primary => (p.control.blend(p.pressed), p.text2, Color32::TRANSPARENT),
            Kind::Secondary | Kind::Chip(_) => {
                let fill = hover_fill(ui, &resp, p.control, p.control.blend(p.hover), p.control.blend(p.pressed));
                (fill, if on { p.text } else { p.text2 }, p.border)
            }
            Kind::Ghost => {
                let fg = if on { self.tint.unwrap_or(p.text) } else { p.text2 };
                (hover_fill(ui, &resp, Color32::TRANSPARENT, p.hover, p.pressed), fg, Color32::TRANSPARENT)
            }
        };
        let radius = if self.size > HIT { (self.size / 2.0) as u8 } else { R_SMALL };
        ui.painter().rect(rect, radius, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
        let mut x = rect.center().x - inner / 2.0;
        for g in parts {
            ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g.clone(), fg);
            x += g.size().x + S;
        }
        focus_ring(ui, &resp, rect, radius);
        resp
    }
}

/// An icon-only toolbar button with a tooltip; true when clicked.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str) -> bool {
    ui.add(Btn::icon(icon, tip)).on_hover_text(tip).clicked()
}

/// A row of a popup menu: an optional check mark column, the label and a dimmed shortcut.
pub fn menu_item(ui: &mut Ui, label: &str, checked: Option<bool>, shortcut: &str) -> Response {
    menu_row(ui, label, checked, shortcut, None)
}

/// A menu row that destroys something (Sil): its label in the danger color.
pub fn danger_item(ui: &mut Ui, label: &str, shortcut: &str) -> Response {
    let danger = pal(ui).danger;
    menu_row(ui, label, None, shortcut, Some(danger))
}

fn menu_row(ui: &mut Ui, label: &str, checked: Option<bool>, shortcut: &str, color: Option<Color32>) -> Response {
    let p = pal(ui);
    // As wide as the menu's set minimum or the text, not the whole screen a popup may grow to.
    let text = ui.painter().layout_no_wrap(format!("{label}{shortcut}"), FontId::proportional(14.0), p.text).size().x + 72.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.min_rect().width().max(text), HIT), Sense::click());
    let role = if checked.is_some() { Role::MenuItemCheckBox } else { Role::MenuItem };
    resp.widget_info(|| WidgetInfo::selected(role, ui.is_enabled(), checked == Some(true), label));
    let fill = hover_fill(ui, &resp, Color32::TRANSPARENT, p.hover, p.pressed);
    ui.painter().rect_filled(rect, R_SMALL, fill);
    let fg = if resp.enabled() { color.unwrap_or(p.text) } else { p.text2 };
    let mut x = rect.left() + M;
    if let Some(on) = checked {
        if on {
            ui.painter().text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, CHECK, FontId::proportional(12.0), p.accent);
        }
        x += 24.0;
    }
    ui.painter().text(pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, label, FontId::proportional(14.0), fg);
    ui.painter().text(rect.right_center() - vec2(M, 0.0), egui::Align2::RIGHT_CENTER, shortcut, FontId::proportional(12.0), p.text3);
    focus_ring(ui, &resp, rect, R_SMALL);
    resp
}

/// Windows' toggle switch: 40 × 20, a 12 px thumb that slides and grows under the pointer.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let p = pal(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, HIT), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, name));
    let ctx = ui.ctx();
    let t = ctx.animate_bool_responsive(resp.id, *on);
    let h = ctx.animate_bool_responsive(resp.id.with("hover"), resp.hovered() && resp.enabled());
    let track = Rect::from_center_size(rect.center(), vec2(40.0, 20.0));
    let enabled = resp.enabled();
    let accent = if enabled { p.accent } else { p.text3 };
    let off = if enabled { p.text2 } else { p.text3 };
    let fill = p.control.blend(p.hover.gamma_multiply(h)).lerp_to_gamma(accent, t);
    ui.painter().rect(track, 10, fill, Stroke::new(1.0, off.lerp_to_gamma(accent, t)), StrokeKind::Inside);
    let r = 6.0 + h + if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 };
    let x = egui::lerp(track.left() + 10.0..=track.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, track.center().y), r, off.lerp_to_gamma(p.on_accent, t));
    focus_ring(ui, &resp, track, 10);
    resp
}

/// Pick one of `items` (icon, label); the selected pill slides to its place. `stacked` puts the icon over the label.
pub fn segmented(ui: &mut Ui, width: f32, items: &[(&str, &str)], selected: &mut usize, stacked: bool) -> bool {
    let p = pal(ui);
    let h = if stacked { 52.0 } else { HIT + 4.0 };
    let (rect, bg) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    ui.painter().rect(rect, R, p.hover, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let cell = (rect.width() - 4.0) / items.len() as f32;
    let at = |i: f32| Rect::from_min_size(rect.min + vec2(2.0 + cell * i, 2.0), vec2(cell, h - 4.0));
    let x = ui.ctx().animate_value_with_time(bg.id.with("pill"), *selected as f32, ui.style().animation_time);
    let pill = at(x);
    ui.painter().rect(pill, R_SMALL, p.card.blend(p.selected), Stroke::new(1.0, p.border), StrokeKind::Inside);
    ui.painter().rect_filled(Rect::from_center_size(pill.center_bottom() - vec2(0.0, 3.0), vec2(16.0, 3.0)), 2, p.accent);
    let mut changed = false;
    for (i, (icon, label)) in items.iter().enumerate() {
        let r = at(i as f32);
        let resp = ui.interact(r, bg.id.with(i), Sense::click());
        resp.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), i == *selected, *label));
        if resp.clicked() && i != *selected {
            (*selected, changed) = (i, true);
        }
        if i != *selected {
            ui.painter().rect_filled(r, R_SMALL, hover_fill(ui, &resp, Color32::TRANSPARENT, p.hover, p.pressed));
        }
        let fg = if i == *selected { p.text } else { p.text2 };
        let painter = ui.painter().with_clip_rect(r.shrink(2.0));
        if stacked {
            painter.text(r.center() - vec2(0.0, 9.0), egui::Align2::CENTER_CENTER, *icon, FontId::proportional(18.0), fg);
            // A long translation ("Zuschneiden") gets a smaller font rather than being cut off.
            let width = painter.layout_no_wrap(label.to_string(), FontId::proportional(12.0), fg).size().x;
            let size = (12.0 * (r.width() - 6.0) / width).clamp(9.5, 12.0);
            painter.text(r.center() + vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, *label, FontId::proportional(size), fg);
        } else {
            let text = if icon.is_empty() { label.to_string() } else { format!("{icon}  {label}") };
            painter.text(r.center(), egui::Align2::CENTER_CENTER, text, FontId::proportional(13.0), fg);
        }
        focus_ring(ui, &resp, r, R_SMALL);
    }
    changed
}

/// egui's slider (dragging, keys, screen readers) drawn as Windows draws one: a thin rail, an accent fill from
/// `origin` (the range start if None) and a round thumb with an accent dot. `thumb` false shows it only on hover.
pub fn slider<N: egui::emath::Numeric>(ui: &mut Ui, value: &mut N, range: std::ops::RangeInclusive<N>, width: f32, origin: Option<f64>, thumb: bool) -> Response {
    let p = pal(ui);
    let resp = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = width;
            ui.spacing_mut().interact_size.y = 24.0;
            // egui's own rail and handle are invisible; ours are painted below.
            let w = &mut ui.visuals_mut().widgets;
            for w in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                (w.bg_fill, w.fg_stroke, w.bg_stroke) = (Color32::TRANSPARENT, Stroke::NONE, Stroke::NONE);
            }
            ui.add(egui::Slider::new(value, range.clone()).show_value(false).trailing_fill(false))
        })
        .inner;
    let rect = resp.rect;
    let r = rect.height() / 2.5;
    let xs = rect.x_range().shrink(r);
    let (lo, hi) = (range.start().to_f64(), range.end().to_f64());
    let x_of = |v: f64| egui::remap_clamp(v as f32, lo as f32..=hi as f32, xs.min..=xs.max);
    let (x, x0) = (x_of((*value).to_f64()), x_of(origin.unwrap_or(lo)));
    let y = rect.center().y;
    let enabled = resp.enabled();
    let painter = ui.painter();
    painter.rect_filled(Rect::from_x_y_ranges(xs.min..=xs.max, y - 2.0..=y + 2.0), 2, p.text3.gamma_multiply(0.6));
    let accent = if enabled { p.accent } else { p.text3 };
    painter.rect_filled(Rect::from_x_y_ranges(x.min(x0)..=x.max(x0), y - 2.0..=y + 2.0), 2, accent);
    let h = ui.ctx().animate_bool_responsive(resp.id.with("hover"), (resp.hovered() || resp.dragged()) && enabled);
    if thumb || h > 0.0 {
        let alpha = if thumb { 1.0 } else { h };
        let c = pos2(x, y);
        painter.circle(c, 10.0, p.card.blend(p.selected).gamma_multiply(alpha), Stroke::new(1.0, p.border.gamma_multiply(alpha)), );
        let dot = if resp.dragged() { 4.0 } else { 5.0 + h };
        painter.circle_filled(c, dot, accent.gamma_multiply(alpha));
    }
    focus_ring(ui, &resp, Rect::from_center_size(pos2(x, y), vec2(20.0, 20.0)), 10);
    resp
}

/// A setting or tool line in a card: icon, title and a wrapped description on the left, the control on the right,
/// centered on the text block (its height is remembered from the last frame).
pub fn setting_row<R>(ui: &mut Ui, icon: &str, title: &str, desc: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui);
    let id = ui.scope_id().with(title);
    let stored = ui.ctx().data(|d| d.get_temp::<f32>(id));
    let height = stored.unwrap_or(40.0).max(40.0);
    let (text_h, r) = egui::Sides::new()
        .shrink_left()
        .height(height)
        .spacing(XL)
        .wrap()
        .show(
            ui,
            |ui| {
                if !icon.is_empty() {
                    ui.add_sized([20.0, 20.0], egui::Label::new(egui::RichText::new(icon).size(18.0).color(p.text2)).selectable(false));
                    ui.add_space(M);
                }
                let block = ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(egui::RichText::new(title).color(p.text)).selectable(false));
                    if !desc.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(desc).size(12.0).color(p.text2)).selectable(false));
                    }
                });
                block.response.rect.height()
            },
            control,
        );
    if stored.is_none_or(|s| (s - text_h).abs() > 0.5) {
        ui.ctx().data_mut(|d| d.insert_temp(id, text_h));
        ui.ctx().request_repaint();
    }
    r
}

/// The round "previous"/"next" button at a canvas edge, faded in by `t` (0..=1); None while invisible.
pub fn edge_button(ui: &mut Ui, center: egui::Pos2, icon: &str, name: &str, t: f32) -> Option<Response> {
    if t <= 0.0 {
        return None;
    }
    let p = pal(ui);
    let rect = Rect::from_center_size(center, Vec2::splat(40.0));
    let resp = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let fill = hover_fill(ui, &resp, p.card, p.card.blend(p.pressed), p.card.blend(p.pressed));
    ui.painter().circle(center, 20.0, fill.gamma_multiply(0.92 * t), Stroke::new(1.0, p.border.gamma_multiply(t)));
    ui.painter().text(center, egui::Align2::CENTER_CENTER, icon, FontId::proportional(14.0), p.text.gamma_multiply(t));
    Some(resp.on_hover_text(name))
}

/// A black gradient laid over a video so controls stay readable on any frame: `stops` are (0..=1 down `rect`, opacity).
pub fn scrim(painter: &egui::Painter, rect: Rect, stops: &[(f32, f32)]) {
    let mut mesh = egui::Mesh::default();
    for (i, &(t, a)) in stops.iter().enumerate() {
        let (y, c) = (egui::lerp(rect.top()..=rect.bottom(), t), Color32::from_black_alpha((a * 255.0).round() as u8));
        mesh.colored_vertex(pos2(rect.left(), y), c);
        mesh.colored_vertex(pos2(rect.right(), y), c);
        if i > 0 {
            let k = 2 * i as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    painter.add(mesh);
}

/// A short message near the bottom of the window that fades out; `life` is how long it stays (seconds), `age` how long
/// it has been up. Error messages get the danger color.
pub fn toast(ctx: &egui::Context, text: &str, age: f64, life: f64, lift: f32) {
    let p = of(ctx.theme() == egui::Theme::Dark);
    let fade = ctx.global_style().animation_time as f64;
    let alpha = if fade > 0.0 { (age / fade).min((life - age) / (2.0 * fade)).clamp(0.0, 1.0) as f32 } else { 1.0 };
    let (icon, color) = if crate::lang::failed(text) { ("\u{E783}", p.danger) } else { ("\u{E946}", p.accent) };
    egui::Area::new(egui::Id::unique("toast"))
        .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -lift))
        .order(egui::Order::Foreground)
        .interactable(false)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.multiply_opacity(alpha);
            let width = (ctx.content_rect().width() - 2.0 * XL).min(560.0);
            Frame::popup(ui.style()).inner_margin(Margin::symmetric(L as i8, 10)).show(ui, |ui| {
                ui.set_max_width(width);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(icon).size(16.0).color(color));
                    // Wrapped, not cut: the saved cut's message explains itself in its second sentence.
                    ui.add(egui::Label::new(egui::RichText::new(text).color(p.text)).wrap());
                });
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_contrast_is_at_least_4_5() {
        for p in [DARK, LIGHT, of(true), of(false)] {
            // Over every surface text sits on; the window color under it makes translucent layers opaque.
            for bg in [p.window, p.content, p.window.blend(p.card), p.window.blend(p.control)] {
                for (name, fg) in [("text", p.text), ("text2", p.text2)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{name} on {bg:?} (dark {}): {c:.2}", p.dark);
                }
            }
            // Labels on primary buttons.
            assert!(contrast(p.on_accent, p.accent) >= 4.5, "on accent (dark {})", p.dark);
        }
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    }
}
