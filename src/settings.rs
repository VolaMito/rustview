//! The settings file (`%APPDATA%\RustView\ayarlar.ini`, one `key=value` per line), the app's data folder and the settings page.
use super::*;

/// One line per setting: name, type, default, and optionally which values are valid.
/// A missing, unreadable or invalid value keeps the default; unknown keys are ignored.
macro_rules! settings {
    ($($(#[$doc:meta])* $key:ident: $ty:ty = $default:expr $(, if $ok:expr)?;)*) => {
        #[derive(Clone, PartialEq, Debug)]
        pub struct Settings {
            $($(#[$doc])* pub $key: $ty,)*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($key: $default,)* }
            }
        }

        impl Settings {
            fn parse_keys(text: &str) -> Self {
                let mut s = Self::default();
                for line in text.lines() {
                    let Some((key, value)) = line.split_once('=') else { continue };
                    match key.trim() {
                        $(stringify!($key) => {
                            let Some(v) = <$ty as Value>::read(value.trim()) else { continue };
                            $(if !($ok)(&v) { continue; })?
                            s.$key = v;
                        })*
                        _ => {}
                    }
                }
                s
            }

            pub fn to_text(&self) -> String {
                let mut out = String::new();
                $(out += &format!("{}={}\n", stringify!($key), Value::write(&self.$key));)*
                out
            }
        }
    };
}

settings! {
    /// Closing the window hides it and the process waits for the next file (src/background.rs).
    keep_running: bool = true;
    /// The notification-area icon while running in the background (src/tray.rs).
    tray_icon: bool = true;
    /// The home screen's quick setup card, until all main types are ours or it is closed.
    setup_card: bool = true;
    confirm_delete: bool = true;
    jpeg_quality: u8 = 92, if |q: &u8| (50..=100).contains(q);
    remember_window: bool = true;
    /// The last unmaximized window: outer position in physical pixels, inner size in points.
    window: Option<[i32; 4]> = None, if |w: &Option<[i32; 4]>| w.is_some_and(|[_, _, w, h]| (100..=20000).contains(&w) && (100..=20000).contains(&h));
    maximized: bool = false;
    single_instance: bool = true;
    theme: Theme = Theme::System;
    /// The UI language; None (written empty) follows Windows' display language.
    language: Option<lang::Lang> = None;
    /// Photos and videos on black instead of the theme's panel color.
    black_canvas: bool = false;
    wheel_zoom: bool = true;
    preload: bool = true;
    /// Videos decode on the GPU (mpv `hwdec=auto-safe`) instead of the CPU.
    video_hwdec: bool = true;
    /// Long videos start where they were left (see `video::leave_video`).
    video_resume: bool = true;
    /// A video's own or matching subtitle file shows by itself.
    video_subs: bool = true;
    /// Set with the player's volume slider, kept for the next start.
    volume: u8 = 100, if |v: &u8| *v <= 100;
    /// The daily check for a new release, which installs it (src/update.rs). Off: no network unless asked.
    auto_update: bool = true;
}

/// System follows Windows' app mode (also when it changes while rustview runs).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Theme {
    System,
    Dark,
    Light,
}

impl Settings {
    pub fn parse(text: &str) -> Self {
        let mut s = Self::parse_keys(text);
        // Before the theme setting a `background` key colored the canvas of an always dark app. Its default, "dark",
        // was written into every file, so only the two real choices carry over (once: the next save writes `theme`).
        if !text.lines().any(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == "theme")) {
            match text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "background").map(|(_, v)| v.trim()) {
                Some("black") => s.black_canvas = true,
                Some("light") => s.theme = Theme::Light,
                _ => {}
            }
        }
        s
    }
}

trait Value: Sized {
    fn read(s: &str) -> Option<Self>;
    fn write(&self) -> String;
}

impl Value for bool {
    fn read(s: &str) -> Option<Self> {
        match s {
            "true" | "1" => Some(true),
            "false" | "0" => Some(false),
            _ => None,
        }
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl Value for u8 {
    fn read(s: &str) -> Option<Self> {
        s.parse().ok()
    }
    fn write(&self) -> String {
        self.to_string()
    }
}

impl Value for [i32; 4] {
    fn read(s: &str) -> Option<Self> {
        let v: Vec<i32> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        v.try_into().ok()
    }
    fn write(&self) -> String {
        self.map(|v| v.to_string()).join(",")
    }
}

/// Written as an empty value when None.
impl<T: Value> Value for Option<T> {
    fn read(s: &str) -> Option<Self> {
        T::read(s).map(Some)
    }
    fn write(&self) -> String {
        self.as_ref().map_or(String::new(), T::write)
    }
}

impl Value for Theme {
    fn read(s: &str) -> Option<Self> {
        match s {
            "system" => Some(Self::System),
            "dark" => Some(Self::Dark),
            "light" => Some(Self::Light),
            _ => None,
        }
    }
    fn write(&self) -> String {
        match self {
            Self::System => "system",
            Self::Dark => "dark",
            Self::Light => "light",
        }
        .to_owned()
    }
}

impl Value for lang::Lang {
    fn read(s: &str) -> Option<Self> {
        lang::ALL.into_iter().find(|l| l.code() == s)
    }
    fn write(&self) -> String {
        self.code().to_owned()
    }
}

/// `%APPDATA%\RustView`: settings, resume positions, recent files. The bench uses its log's folder, tests none at all.
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    if bench::on() {
        return bench::dir();
    }
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("RustView"))
}

fn path() -> Option<PathBuf> {
    Some(data_dir()?.join("ayarlar.ini"))
}

/// No settings file yet: rustview never ran for this user (a Bakış settings file is only moved over after this).
pub fn first_start() -> bool {
    path().is_some_and(|p| !p.exists())
}

/// The app was called Bakış until 2026-12-14: its folders are renamed once, so settings and resume positions carry over.
pub fn migrate() {
    if cfg!(test) || bench::on() {
        return;
    }
    for var in ["APPDATA", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(var).map(PathBuf::from) else { continue };
        let (old, new) = (base.join("Bakis"), base.join("RustView"));
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(old, new);
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        // Lossy, so one bad byte only spoils its own line.
        path().and_then(|p| std::fs::read(p).ok()).map_or_else(Self::default, |b| Self::parse(&String::from_utf8_lossy(&b)))
    }

    /// Writes a temporary file and renames it, so a crash never leaves half a file.
    pub fn save(&self) -> std::io::Result<()> {
        let path = path().ok_or(std::io::ErrorKind::NotFound)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("ini.tmp");
        // On disk before the rename: after a power cut the new name must not point at an empty or zero-filled file.
        let mut file = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut file, self.to_text().as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, &path)
    }
}

/// The pages of the settings, as the left navigation lists them.
const SECTIONS: [(&str, &str); 7] = [
    ("\u{E7E8}", k("Çalışma şekli")),
    ("\u{E790}", k("Görünüm")),
    ("\u{E8B7}", k("Dosyalar")),
    ("\u{E945}", k("Performans")),
    ("\u{E714}", k("Video")),
    ("\u{E71B}", k("Entegrasyon")),
    ("\u{E895}", k("Güncellemeler")),
];
const SEARCH: &str = "\u{E721}";

/// The search box's case folding: in Turkish İ/I stay apart from i/ı; in the others accents are ignored too, so
/// "video" finds "Vidéo".
fn fold(s: &str) -> String {
    if lang::current() == lang::Lang::Tr {
        return s.chars().map(|c| if c == 'İ' { 'i' } else if c == 'I' { 'ı' } else { c }).collect::<String>().to_lowercase();
    }
    let plain = |c| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ó' | 'ô' | 'õ' | 'ö' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ё' => 'е',
        c => c,
    };
    s.to_lowercase().chars().map(plain).collect()
}

/// Which setting cards to draw: the chosen page's, or every card matching the search, under its page's name.
struct Filter {
    query: String,
    section: usize,
    /// The page whose name was written last (search results only).
    last: Option<usize>,
    shown: usize,
}

impl Filter {
    fn row<R>(&mut self, ui: &mut egui::Ui, section: usize, icon: &str, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui) -> R) -> Option<R> {
        let hit = if self.query.is_empty() { section == self.section } else { fold(title).contains(&self.query) || fold(desc).contains(&self.query) };
        if !hit {
            return None;
        }
        if !self.query.is_empty() && self.last != Some(section) {
            self.last = Some(section);
            ui.add_space(if self.shown == 0 { 0.0 } else { theme::M });
            ui.label(RichText::new(t(SECTIONS[section].1)).font(theme::semibold(14.0)).color(theme::pal(ui).text));
        }
        self.shown += 1;
        let p = theme::pal(ui);
        Some(theme::card(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::setting_row(ui, icon, title, desc, control)
        }).inner)
    }

    /// A card with a switch; true when it was flipped.
    fn toggle(&mut self, ui: &mut egui::Ui, section: usize, icon: &str, on: &mut bool, title: &str, desc: &str) -> bool {
        self.row(ui, section, icon, title, desc, |ui| theme::switch(ui, on, title).changed()).unwrap_or(false)
    }
}

/// Every setting, each a card on its page. Every change takes effect at once.
fn settings_cards(ui: &mut egui::Ui, f: &mut Filter, s: &mut Settings, status: &mut String) {
    let stay = t("Pencereyi kapatınca rustview gizlenip bekler, çift tıklanan fotoğraf ve video anında açılır. Beklerken yaklaşık 6 MB bellek kullanır, işlemci kullanmaz. Kapalıyken pencereyi kapatmak uygulamadan çıkar.");
    f.toggle(ui, 0, "\u{E7E8}", &mut s.keep_running, t("Arka planda çalış"), stay);
    ui.add_enabled_ui(s.keep_running, |ui| {
        // The registry is the truth here, not the settings file: the user may change it elsewhere too.
        let mut start = register::autostart();
        let why = t("Oturum açılınca rustview pencere açmadan arka planda başlar, ilk dosya da anında açılır.");
        if f.toggle(ui, 0, "\u{E770}", &mut start, t("Windows ile başlat"), why) {
            report(status, register::set_autostart(start), if start { t("Windows ile başlayacak.") } else { t("Windows ile başlamayacak.") });
        }
        let tray = t("Saatin yanındaki simgeden rustview açılır, ayarlara gidilir ya da tamamen kapatılır.");
        f.toggle(ui, 0, "\u{E8A7}", &mut s.tray_icon, t("Bildirim alanı simgesi"), tray);
    });

    let themes = [("", t("Sistem")), ("", t("Koyu")), ("", t("Açık"))];
    let why = t("Sistem, Windows'un uygulama rengini izler.");
    f.row(ui, 1, "\u{E790}", t("Tema"), why, |ui| {
        let mut i = [Theme::System, Theme::Dark, Theme::Light].iter().position(|t| *t == s.theme).unwrap_or(0);
        if theme::segmented(ui, 240.0, &themes, &mut i, false) {
            s.theme = [Theme::System, Theme::Dark, Theme::Light][i];
        }
    });
    // Bilingual title: someone who picked a language they cannot read still finds the way back.
    f.row(ui, 1, "\u{E774}", t("Dil / Language"), t("Sistem, Windows'un görüntü dilini izler."), |ui| {
        let name = |choice: Option<lang::Lang>| choice.map_or(t("Sistem"), lang::Lang::name);
        let button = ui.add(Btn::secondary("", name(s.language)).trail(theme::CHEVRON));
        egui::Popup::menu(&button).show(|ui| {
            ui.set_min_width(160.0);
            for choice in std::iter::once(None).chain(lang::ALL.map(Some)) {
                if theme::menu_item(ui, name(choice), Some(s.language == choice), "").clicked() {
                    s.language = choice;
                }
            }
        });
    });
    let black = t("Fotoğraf ve videonun arkasındaki alan temadan bağımsız olarak siyah olur.");
    f.toggle(ui, 1, "\u{E91B}", &mut s.black_canvas, t("Siyah arka plan"), black);
    let wheel = t("Kapalıyken tekerlek önceki ya da sonraki fotoğrafa geçer, Ctrl + tekerlek yakınlaştırır.");
    f.toggle(ui, 1, "\u{E71E}", &mut s.wheel_zoom, t("Fare tekerleği yakınlaştırır"), wheel);
    let window = t("rustview bir sonraki açılışta aynı boyutta, aynı yerde ve tam boy açıksa yine tam boy açılır.");
    f.toggle(ui, 1, "\u{E737}", &mut s.remember_window, t("Pencerenin boyutunu ve yerini hatırla"), window);

    let delete = t("Dosya yine de Geri Dönüşüm Kutusu'na taşınır. Kaydedilmemiş düzenleme varsa her zaman sorulur.");
    f.toggle(ui, 2, "\u{E74D}", &mut s.confirm_delete, t("Silmeden önce sor"), delete);
    let quality = t("JPEG olarak kaydederken kullanılır. Yüksek değer daha iyi görüntü ama daha büyük dosya demek.");
    f.row(ui, 2, "\u{E74E}", t("JPEG kalitesi"), quality, |ui| {
        ui.add_sized([28.0, 20.0], egui::Label::new(RichText::new(s.jpeg_quality.to_string()).color(theme::pal(ui).text2)));
        theme::slider(ui, &mut s.jpeg_quality, 50..=100, 160.0, None, true).accessible_name(t("JPEG kalitesi"));
    });

    let preload = t("Sonraki ve önceki fotoğraf arka planda hazırlanır, oklarla geçiş beklemeden olur. Biraz daha bellek kullanır.");
    f.toggle(ui, 3, "\u{E945}", &mut s.preload, t("Komşu fotoğrafları önceden yükle"), preload);

    let gpu = t("Videoyu ekran kartı çözer, işlemci boşta kalır. Kapalıyken video biraz daha hızlı açılır ama işlemciyi daha çok kullanır.");
    f.toggle(ui, 4, "\u{E7F4}", &mut s.video_hwdec, t("GPU hızlandırma"), gpu);
    let resume = t("5 dakikadan uzun bir video yeniden açıldığında bırakıldığı yerden başlar.");
    f.toggle(ui, 4, "\u{E768}", &mut s.video_resume, t("Kaldığı yerden devam et"), resume);
    let subs = t("Videonun içindeki ya da yanındaki altyazı kendiliğinden açılır. Oynatırken altyazı düğmesinden değiştirilebilir.");
    f.toggle(ui, 4, "\u{ED1E}", &mut s.video_subs, t("Altyazıları göster"), subs);

    let single = t("rustview açıkken çift tıklanan fotoğraf yeni pencere yerine açık pencerede gösterilir.");
    f.toggle(ui, 5, "\u{E737}", &mut s.single_instance, t("Tek pencere"), single);
    let registered = register::registered();
    let mut on = registered == Some(true);
    let why = match registered {
        None => t("rustview, Windows'un \"Birlikte aç\" listesinde ve varsayılan uygulamalar sayfasında yer almaz."),
        Some(true) => t("rustview fotoğraf ve video türleri için Windows'a kayıtlı. Kapatınca kayıt silinir."),
        Some(false) => t("Kayıt başka bir konumdaki rustview.exe'yi gösteriyor. Bu kopya için yeniden aç."),
    };
    if f.toggle(ui, 5, "\u{E71B}", &mut on, t("Varsayılan uygulama kaydı"), why) {
        if on {
            report(status, register::register(), t("Kaydedildi."));
        } else {
            report(status, register::unregister(), t("Kayıt kaldırıldı."));
        }
    }
    let make = t("Windows uygulamaların kendini varsayılan yapmasına izin vermez: açılan Windows Ayarları'nda her türe tıklayıp rustview'i seç.");
    if f.row(ui, 5, "\u{E73E}", t("Varsayılan uygulama yap"), make, |ui| ui.add(theme::Btn::secondary("\u{E8A7}", t("Windows Ayarları"))).clicked()) == Some(true) {
        match registered {
            Some(true) => register::open_default_apps(),
            _ => report(status, register::register().map(|()| register::open_default_apps()), t("Kaydedildi.")),
        }
    }
    let card = t("Ana sayfada hangi türlerin rustview ile açıldığını gösterir; hepsi rustview'deyken kendiliğinden gizlenir.");
    f.toggle(ui, 5, "\u{E80F}", &mut s.setup_card, t("Hızlı kurulum kartı"), card);

    let auto = t("Günde en çok bir kez GitHub'daki son sürüme bakılır. Yenisi indirilir, doğrulanır ve bir sonraki açılışta kullanılır. Kapalıyken rustview kendiliğinden internete bağlanmaz.");
    f.toggle(ui, 6, "\u{E895}", &mut s.auto_update, t("Güncellemeleri otomatik kur"), auto);
    let (state, busy) = (update::state(), update::busy());
    let result = if busy { t("Denetleniyor…").to_owned() } else { state.text().unwrap_or_else(|| t("Henüz denetlenmedi.").to_owned()) };
    f.row(ui, 6, "\u{E946}", &t!("Sürüm {}", env!("CARGO_PKG_VERSION")), &result, |ui| {
        // A new exe is already in place: the one button that matters is to start using it.
        if update::ready() {
            if ui.add(Btn::primary("\u{E72C}", t("Yeniden başlat"))).clicked() {
                update::request_restart();
            }
        } else if ui.add_enabled(!busy, Btn::secondary("", t("Şimdi denetle"))).clicked() {
            update::check_now(ui.ctx());
        }
        if state.available && !busy && ui.add(Btn::secondary("\u{E8A7}", t("Sürümler sayfası"))).clicked() {
            update::open_releases();
        }
    });
}

/// One page in the left navigation: 36 px, the selected one filled and marked with a short accent bar.
fn nav_item(ui: &mut egui::Ui, icon: &str, name: &str, selected: bool, narrow: bool) -> egui::Response {
    let p = theme::pal(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, name));
    let t = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered());
    let fill = if selected { p.selected } else { Color32::TRANSPARENT.lerp_to_gamma(p.hover, t) };
    ui.painter().rect_filled(rect, theme::R_SMALL, fill);
    if selected {
        let bar = Rect::from_center_size(pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 2, p.accent);
    }
    let x = if narrow { rect.center().x } else { rect.left() + theme::L };
    let align = if narrow { egui::Align2::CENTER_CENTER } else { egui::Align2::LEFT_CENTER };
    ui.painter().text(pos2(x, rect.center().y), align, icon, FontId::proportional(16.0), p.text);
    if narrow {
        return resp.on_hover_text(name);
    }
    ui.painter().text(pos2(x + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, name, FontId::proportional(14.0), p.text);
    resp
}

/// The search box: 32 px, an accent line under it while typing, as Windows draws a focused text box.
fn search(ui: &mut egui::Ui, query: &mut String) {
    let p = theme::pal(ui);
    let frame = Frame::new().fill(p.control).stroke(Stroke::new(1.0, p.border)).corner_radius(theme::R_SMALL).inner_margin(Margin::symmetric(10, 0));
    let shown = frame.show(ui, |ui| {
        ui.set_height(theme::HIT);
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(SEARCH).size(14.0).color(p.text2));
            // Room for the clear button, so nothing spills past the box.
            let width = ui.available_width() - if query.is_empty() { 0.0 } else { theme::HIT + theme::S };
            let edit = egui::TextEdit::singleline(query).hint_text(t("Ayarlarda ara")).frame(egui::Frame::NONE).desired_width(width).min_size(vec2(0.0, theme::HIT)).vertical_align(egui::Align::Center);
            let resp = ui.add(edit).accessible_name(t("Ayarlarda ara"));
            if !query.is_empty() && theme::icon_button(ui, "\u{E711}", t("Aramayı temizle")) {
                query.clear();
            }
            resp.has_focus()
        })
        .inner
    });
    if shown.inner {
        let r = shown.response.rect;
        ui.painter().rect_filled(Rect::from_min_max(pos2(r.left() + 1.0, r.bottom() - 2.0), pos2(r.right() - 1.0, r.bottom())), 1, p.accent);
    }
}

/// Writes the status line for a registry change.
fn report(status: &mut String, result: windows::core::Result<()>, done: &str) {
    *status = match result {
        Ok(()) => done.to_owned(),
        Err(e) => t!("Yapılamadı: {}", e),
    };
}

impl App {
    /// Every change is saved at once; there is no Save button.
    /// Navigation on the left (icons only on narrow windows), the chosen page's cards on the right, a search over all.
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.clone();
        let p = theme::pal(ui);
        let narrow = ui.available_width() < 720.0;
        egui::Panel::left("nav")
            .exact_size(if narrow { 60.0 } else { 232.0 })
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(p.window).inner_margin(Margin { left: 8, right: 4, top: 4, bottom: 8 }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (i, (icon, name)) in SECTIONS.iter().enumerate() {
                    if nav_item(ui, icon, t(name), i == self.section && self.query.is_empty(), narrow).clicked() {
                        (self.section, self.query) = (i, String::new());
                    }
                }
            });
        let (s, status) = (&mut self.settings, &mut self.status);
        let (query, section) = (&mut self.query, self.section);
        let frame = Frame::new().fill(p.window).inner_margin(Margin { left: 4, right: 8, top: 0, bottom: 8 });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            theme::inset(&p, p.content).show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let width = (ui.available_width() - 2.0 * theme::XL).min(860.0);
                    ui.horizontal(|ui| {
                        ui.add_space((ui.available_width() - width) / 2.0);
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.add_space(theme::XL);
                            search(ui, query);
                            ui.add_space(theme::XL);
                            let title = if query.is_empty() { t(SECTIONS[section].1).to_owned() } else { t!("\"{}\" için sonuçlar", query.trim()) };
                            ui.add(egui::Label::new(RichText::new(title).font(theme::semibold(24.0)).color(p.text)).truncate());
                            ui.add_space(theme::M);
                            ui.spacing_mut().item_spacing.y = theme::XS;
                            let mut f = Filter { query: fold(query.trim()), section, last: None, shown: 0 };
                            settings_cards(ui, &mut f, s, status);
                            if f.shown == 0 {
                                ui.label(RichText::new(t("Eşleşen ayar yok. Başka bir sözcük dene.")).color(p.text2));
                            }
                            ui.add_space(theme::XL);
                        });
                    });
                });
            });
        });
        // Starting with Windows only to exit again would be pointless.
        if before.keep_running && !self.settings.keep_running {
            let _ = register::set_autostart(false);
        }
        if (self.settings.keep_running, self.settings.tray_icon) != (before.keep_running, before.tray_icon) {
            self.sync_tray(ui.ctx());
        }
        update::set_auto(self.settings.auto_update);
        // Every text is looked up each frame, so the next frame is in the new language.
        if self.settings.language != before.language {
            lang::set(self.settings.language);
            theme::fonts(ui.ctx());
            ui.ctx().request_repaint();
        }
        if self.settings.video_hwdec != before.video_hwdec {
            self.video.send(&["set", "hwdec", if self.settings.video_hwdec { "auto-safe" } else { "no" }]);
        }
        if self.settings != before
            && let Err(e) = self.settings.save()
        {
            self.status = t!("Ayarlar kaydedilemedi: {}", e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_empty_file_gives_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert!(Settings::default().confirm_delete && Settings::default().jpeg_quality == 92);
    }

    #[test]
    fn each_key_falls_back_on_its_own() {
        let s = Settings::parse(
            "garbage\n=\nconfirm_delete=false\njpeg_quality=20\nwheel_zoom=perhaps\nunknown=1\n\
             background=light\nwindow=10,20,5,600\nsingle_instance = 0 \r\nremember_window",
        );
        assert!(!s.confirm_delete);
        assert_eq!(s.jpeg_quality, 92, "out of range");
        assert!(s.wheel_zoom, "not a bool");
        assert_eq!(s.theme, Theme::Light, "the old canvas color");
        assert_eq!(s.window, None, "too small");
        assert!(!s.single_instance, "spaces and CRLF");
        assert!(s.remember_window);
        assert_eq!(Settings::parse("jpeg_quality=300").jpeg_quality, 92);
        assert_eq!(Settings::parse("jpeg_quality=100").jpeg_quality, 100);
        assert_eq!(Settings::parse("window=1,2,3").window, None);
        assert_eq!(Settings::parse("window=-10, 20,800,600").window, Some([-10, 20, 800, 600]));
    }

    #[test]
    fn written_text_reads_back() {
        let s = Settings { jpeg_quality: 70, window: Some([5, 6, 700, 500]), theme: Theme::Dark, maximized: true, keep_running: false, ..Default::default() };
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert_eq!(Settings::parse(&Settings::default().to_text()), Settings::default());
        let s = Settings { theme: Theme::Light, black_canvas: true, ..Default::default() };
        assert_eq!(Settings::parse(&s.to_text()), s);
        for language in std::iter::once(None).chain(lang::ALL.map(Some)) {
            let s = Settings { language, ..Default::default() };
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
        assert!(Settings::default().to_text().contains("\nlanguage=\n"), "system is written empty");
        assert_eq!(Settings::parse("language=xx").language, None);
    }

    #[test]
    fn bakis_file_keeps_its_values_and_runs_in_background() {
        // A settings file written by Bakış: the new keys take their defaults, the black canvas stays.
        let s = Settings::parse("background=black\nsingle_instance=false\n");
        assert!(s.keep_running && s.tray_icon && s.setup_card && !s.single_instance);
        assert!(s.black_canvas && s.theme == Theme::System);
        // The old default was in every file: it must not pin the theme to dark.
        assert_eq!(Settings::parse("background=dark\n").theme, Theme::System);
        // Once `theme` is written, `background` is history.
        assert_eq!(Settings::parse("theme=dark\nbackground=light\n").theme, Theme::Dark);
    }

    #[test]
    fn search_folds_turkish_case() {
        assert!(fold("Silmeden önce sor").contains(&fold("SİL")));
        assert!(fold("Işık").contains(&fold("IŞ")) && !fold("Işık").contains(&fold("İŞ")));
        assert!(fold("JPEG kalitesi").contains("jpeg"));
    }

    #[test]
    fn search_folds_case_and_accents_in_other_languages() {
        lang::set(Some(lang::Lang::Fr));
        assert!(fold("Vidéo").contains(&fold("VIDEO")) && fold("Paramètres Windows").contains(&fold("parametres w")));
        lang::set(Some(lang::Lang::En));
        // No Turkish dotless i: "IMAGE" finds "image".
        assert!(fold("Black background").contains(&fold("BACK")) && fold("Image").contains(&fold("IMAGE")));
        lang::set(Some(lang::Lang::De));
        assert!(fold("Größe ändern").contains(&fold("ANDERN")));
        lang::set(Some(lang::Lang::Ru));
        assert!(fold("Чёрный фон").contains(&fold("ЧЕРН")));
        lang::set(None);
    }

    #[test]
    fn tests_have_no_data_folder() {
        assert!(data_dir().is_none() && path().is_none() && !first_start());
    }
}
