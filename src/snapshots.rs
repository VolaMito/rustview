//! Draws the real UI into PNG files under `target\snapshots`, without a window, for people and agents to look at.
//! Always overwritten and never compared, so another GPU's pixels cannot fail the tests.
//! Regenerate with `cargo test --release snapshots`. Names: `<screen>[-<en|de|es|fr>]-<koyu|acik>-<width>x<height>[-1.5x].png`,
//! no language part for Turkish.
use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use image::Rgba;

/// A made-up photo: sky to ground gradient, a sun and a dark block, so crops and filters show.
fn photo(w: u32, h: u32) -> RgbaImage {
    let (wf, hf) = (w as f32, h as f32);
    RgbaImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / wf, y as f32 / hf);
        let (dx, dy) = (x as f32 - wf * 0.7, y as f32 - hf * 0.3);
        if dx * dx + dy * dy < (wf.min(hf) * 0.12).powi(2) {
            Rgba([255, 205, 80, 255])
        } else if (0.15..0.4).contains(&u) && (0.55..0.85).contains(&v) {
            Rgba([35, 45, 55, 255])
        } else {
            Rgba([(40.0 + 160.0 * u) as u8, (80.0 + 120.0 * v) as u8, (210.0 - 130.0 * v) as u8, 255])
        }
    })
}

/// Shows `img` as if `name` had been opened from a folder of three photos.
fn show(app: &mut App, img: RgbaImage, name: &str) {
    let path = PathBuf::from(format!(r"C:\Resimler\Tatil 2026\{name}"));
    app.files = vec![PathBuf::from("a.jpg"), path.clone(), PathBuf::from("z.jpg")];
    (app.img, app.path, app.bytes, app.tex, app.fit, app.sel) = (Some(img), Some(path), 2_400_000, None, true, None);
    (app.thumb, app.preview, app.swatches) = (None, None, None);
}

fn harness(size: [f32; 2], theme: egui::Theme, scale: f32) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(size).with_pixels_per_point(scale).with_theme(theme).with_render_cursor(false).wgpu().build_eframe(|cc| {
        theme::setup(&cc.egui_ctx);
        App::new(Loader::new())
    });
    // The harness has no Windows to follow, so "Sistem" would always be dark here.
    h.state_mut().settings.theme = if theme == egui::Theme::Dark { settings::Theme::Dark } else { settings::Theme::Light };
    h
}

fn saver(size: [f32; 2], theme: egui::Theme, scale: f32) -> impl Fn(&mut Harness<App>, &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"target\snapshots");
    std::fs::create_dir_all(&dir).unwrap();
    let mode = if theme == egui::Theme::Dark { "koyu" } else { "acik" };
    let tail = if scale == 1.0 { String::new() } else { format!("-{scale}x") };
    let language = if lang::current() == lang::Lang::Tr { String::new() } else { format!("-{}", lang::current().code()) };
    move |h: &mut Harness<App>, name: &str| {
        h.run();
        let file = dir.join(format!("{name}{language}-{mode}-{}x{}{tail}.png", size[0], size[1]));
        h.render().unwrap().save(&file).unwrap();
    }
}

/// The home screen as on a first start: the setup card with some types already ours, and recent files.
fn home(h: &mut Harness<App>) {
    let app = h.state_mut();
    app.first_run = true;
    app.defaults = Some(vec![true, true, false, true, false, false, true, false, false, false, true]);
    app.recent = Some(
        [
            r"C:\Resimler\Tatil 2026\IMG_20261213_154512_HDR deniz kenarında gün batımı (kopya 2).jpg",
            r"C:\Videolar\Yaz tatili 2026 - deniz kenarında uzun bir akşam yürüyüşü.mkv",
            r"C:\Users\Mito\Downloads\ekran görüntüsü.png",
            r"D:\Arşiv\2019\Düğün fotoğrafları ve videoları (aile arşivi, düzenlenmemiş)\DSC_0042.JPG",
        ]
        .map(PathBuf::from)
        .to_vec(),
    );
}

fn snap(size: [f32; 2], theme: egui::Theme) {
    let mut h = harness(size, theme, 1.0);
    let shot = saver(size, theme, 1.0);
    home(&mut h);
    shot(&mut h, "01-ana-sayfa-kurulum");
    (h.state_mut().first_run, h.state_mut().settings.setup_card) = (false, false);
    // Windows' own part of the message comes in Windows' language.
    let denied = if lang::current() == lang::Lang::Tr { "Erişim engellendi. (os error 5)" } else { "Access is denied. (os error 5)" };
    h.state_mut().status = t!("Kaydedilemedi: {}", denied);
    shot(&mut h, "01b-ana-sayfa-bildirim");
    h.state_mut().status.clear();
    h.state_mut().settings.setup_card = true;
    show(h.state_mut(), photo(1600, 1000), "IMG_20261213_154512_HDR deniz kenarında gün batımı (kopya 2).jpg");
    shot(&mut h, "02-foto");
    // The pointer near the right edge brings the "next" button; a status message shows as a toast.
    h.hover_at(pos2(size[0] - 40.0, size[1] / 2.0));
    h.state_mut().status = t("Panoya kopyalandı").to_owned();
    shot(&mut h, "02b-foto-ok-bildirim");
    h.state_mut().status.clear();
    h.hover_at(pos2(size[0] / 2.0, 20.0));
    show(h.state_mut(), photo(900, 1400), "portre.png");
    shot(&mut h, "03-dikey");
    // The info panel with a camera's facts (made up: the path is no real file, so nothing would be read), then the
    // right-click menu over the photo.
    show(h.state_mut(), photo(1600, 1000), "IMG_2041.jpg");
    let app = h.state_mut();
    let facts = exif::Facts {
        taken: Some("13.12.2026 15:45".to_owned()),
        camera: Some("Canon EOS R6".to_owned()),
        lens: Some("RF24-105mm F4 L IS USM".to_owned()),
        exposure: Some("1/250 s".to_owned()),
        aperture: Some("f/8".to_owned()),
        iso: Some(100),
        focal: Some("35 mm".to_owned()),
        flash: Some(false),
        gps: Some((41.008238, 28.978359)),
    };
    app.facts = Some((app.path.clone().unwrap(), Arc::new(OnceLock::from((Some("13.12.2026 18:02".to_owned()), Some(facts))))));
    app.details = true;
    shot(&mut h, "02c-foto-bilgi");
    let at = pos2(size[0] * 0.3, size[1] / 2.0);
    h.hover_at(at);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.step();
    }
    shot(&mut h, "02d-foto-menu");
    h.key_press(Key::Escape);
    h.state_mut().details = false;
    h.hover_at(pos2(size[0] / 2.0, 20.0));

    show(h.state_mut(), photo(1600, 1000), "deniz kenarında gün batımı.jpg");
    h.state_mut().panel = true;
    for (tab, name) in [(Tab::Crop, "04-kirp"), (Tab::Light, "05-iyilestir"), (Tab::Filter, "06-filtreler"), (Tab::Blur, "07-bulanik")] {
        h.state_mut().tab = tab;
        shot(&mut h, name);
    }
    let app = h.state_mut();
    // With a selection and text, so the live text preview is drawn too.
    (app.tab, app.text, app.sel) = (Tab::Add, "Merhaba".to_owned(), Some(Rect::from_min_size(pos2(200.0, 150.0), vec2(500.0, 120.0))));
    shot(&mut h, "08-ekle");

    (h.state_mut().panel, h.state_mut().sel) = (false, None);
    h.state_mut().page = true;
    shot(&mut h, "09-ayarlar");
    h.state_mut().section = 1;
    shot(&mut h, "09c-ayarlar-gorunum");
    h.state_mut().query = "video".to_owned();
    shot(&mut h, "09d-ayarlar-arama");
    (h.state_mut().query, h.state_mut().section, h.state_mut().page) = (String::new(), 0, false);
    h.run();
    h.get_by_label(t("Kaydet")).click();
    shot(&mut h, "10-kaydet-menu");
    h.key_press(Key::Escape);

    video(&mut h);
    shot(&mut h, "11-video");
    h.state_mut().video.state.paused = true;
    h.state_mut().status.clear();
    h.get_by_label(t("Altyazı")).click();
    shot(&mut h, "12-video-altyazi");
    h.key_press(Key::Escape);
    if let Some(speed) = h.query_by_label("1,25×") {
        speed.click();
        shot(&mut h, "13-video-hiz");
        h.key_press(Key::Escape);
    }
    // Hovering the seek bar shows the time under the pointer.
    h.hover_at(pos2(size[0] * 0.3, size[1] - video::BOTTOM_H + 20.0));
    shot(&mut h, "14-video-sarma");
    h.get_by_label(t("Sesi kapat (M)")).hover();
    shot(&mut h, "15-video-ses");
    h.hover_at(pos2(size[0] / 2.0, size[1] / 2.0));
    h.get_by_label(t("Diğer")).click();
    shot(&mut h, "16-video-diger");
    h.key_press(Key::Escape);
    // Cut marks on the seek bar, the saved cut's long toast; then the menu with its cut items enabled.
    h.state_mut().video.cut = [Some(2400.0), Some(1800.0)];
    let name = "Yaz tatili 2026 - deniz kenarında uzun bir akşam yürüyüşü 30.00-40.00.mkv";
    h.state_mut().status = t!("Kesit kaydedildi: {}. Yeniden kodlanmadığı için önceki anahtar kareden başlar, birkaç saniye uzun olabilir.", name);
    shot(&mut h, "17-video-kesit");
    h.get_by_label(t("Diğer")).click();
    shot(&mut h, "17b-video-kesit-menu");
    h.key_press(Key::Escape);
    (h.state_mut().video.cut, h.state_mut().status) = ([None; 2], String::new());
}

/// A video, with made-up player state (no OpenGL here, so the frame is a white stand-in), a toast over it.
fn video(h: &mut Harness<App>) {
    let path = PathBuf::from(r"C:\Videolar\Yaz tatili 2026 - deniz kenarında uzun bir akşam yürüyüşü.mkv");
    let app = h.state_mut();
    app.files = vec![PathBuf::from("a.mp4"), path.clone(), PathBuf::from("z.jpg")];
    (app.img, app.tex, app.path, app.panel) = (None, None, Some(path), false);
    app.status = t!("Kare kaydedildi: {}", "Yaz tatili 2026 - deniz kenarında uzun bir akşam yürüyüşü 1.02.03.png");
    let track = |id, sub, name: &str, on| video::Track { id, sub, name: name.to_owned(), on };
    app.video.state = video::State {
        pos: 3723.0,
        dur: 5843.0,
        volume: 70.0,
        speed: 1.25,
        loaded: true,
        tracks: vec![track(1, false, "Türkçe", true), track(2, false, "English", false), track(1, true, "tur", true), track(2, true, "eng", false)],
        ..Default::default()
    };
}

/// The video controls as the window narrows to its smallest: what drops out and when.
fn narrow(theme: egui::Theme) {
    for size in [[640.0, 400.0], [520.0, 360.0]] {
        let mut h = harness(size, theme, 1.0);
        video(&mut h);
        h.state_mut().status.clear();
        saver(size, theme, 1.0)(&mut h, "11-video");
        h.get_by_label(t("Diğer")).click();
        saver(size, theme, 1.0)(&mut h, "16-video-diger");
        h.key_press(Key::Escape);
        // The photo's right-click menu, taller than these windows: it scrolls.
        show(h.state_mut(), photo(1600, 1000), "IMG_2041.jpg");
        let at = pos2(size[0] * 0.3, size[1] / 2.0);
        h.hover_at(at);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
            h.step();
        }
        saver(size, theme, 1.0)(&mut h, "02d-foto-menu");
    }
}

/// The same screens at 150 % (a laptop's usual scale): the window keeps its pixels, so there are fewer points.
fn scaled(theme: egui::Theme) {
    let size = [1280.0 / 1.5, 800.0 / 1.5];
    let mut h = harness(size, theme, 1.5);
    let shot = saver([1280.0, 800.0], theme, 1.5);
    home(&mut h);
    shot(&mut h, "01-ana-sayfa-kurulum");
    show(h.state_mut(), photo(1600, 1000), "deniz kenarında gün batımı.jpg");
    (h.state_mut().panel, h.state_mut().tab) = (true, Tab::Filter);
    shot(&mut h, "06-filtreler");
    video(&mut h);
    shot(&mut h, "11-video");
}

/// The whole settings page in one tall picture.
fn settings_page() {
    let mut h = harness([900.0, 1500.0], egui::Theme::Dark, 1.0);
    h.state_mut().page = true;
    h.run();
    h.render().unwrap().save(Path::new(env!("CARGO_MANIFEST_DIR")).join(r"target\snapshots\09b-ayarlar-tam.png")).unwrap();
    // Narrower than 720: the menu folds to icons.
    let mut h = harness([640.0, 520.0], egui::Theme::Light, 1.0);
    (h.state_mut().page, h.state_mut().section) = (true, 4);
    saver([640.0, 520.0], egui::Theme::Light, 1.0)(&mut h, "09e-ayarlar-dar");
    // Updates: a newer version this folder cannot take, so the releases page link shows too.
    pretend_update();
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        let mut h = harness([1280.0, 800.0], theme, 1.0);
        (h.state_mut().page, h.state_mut().section) = (true, 6);
        saver([1280.0, 800.0], theme, 1.0)(&mut h, "09f-ayarlar-guncelleme");
    }
    // A newer version already downloaded and in place: the one button is "Yeniden başlat", not "Şimdi denetle".
    update::pretend(update::State { last: Some(1), available: false, outcome: "installed".to_owned(), version: "0.2.0".to_owned(), when: "15.12.2026 18:51".to_owned() });
    let mut h = harness([1280.0, 800.0], egui::Theme::Dark, 1.0);
    (h.state_mut().page, h.state_mut().section) = (true, 6);
    saver([1280.0, 800.0], egui::Theme::Dark, 1.0)(&mut h, "09h-ayarlar-guncelle-hazir");
    pretend_update();
    let mut h = harness([800.0, 520.0], egui::Theme::Dark, 1.0);
    h.state_mut().status = t("Güncelleme hazır, bir sonraki açılışta kullanılacak").to_owned();
    saver([800.0, 520.0], egui::Theme::Dark, 1.0)(&mut h, "01c-ana-sayfa-guncelleme");
    // The language menu, "Sistem" chosen.
    let mut h = harness([1280.0, 800.0], egui::Theme::Dark, 1.0);
    (h.state_mut().page, h.state_mut().section) = (true, 1);
    h.run();
    h.get_by_role_and_label(egui::Role::Button, t("Sistem")).click();
    saver([1280.0, 800.0], egui::Theme::Dark, 1.0)(&mut h, "09g-ayarlar-dil");
}

/// Updates: a newer version this folder cannot take, so the releases page link shows too.
fn pretend_update() {
    let (outcome, version, when) = ("available".to_owned(), "0.2.0".to_owned(), "14.12.2026 10:30".to_owned());
    update::pretend(update::State { last: Some(1), available: true, outcome, version, when });
}

/// The other languages, dark: every screen at 1280×800 and, for the longest (German, French, Russian), at 800×520 too; every
/// settings page, the language menu open, and the update toast.
fn languages() {
    pretend_update();
    for l in lang::ALL.into_iter().filter(|l| *l != lang::Lang::Tr) {
        lang::set(Some(l));
        let sizes: &[[f32; 2]] = if matches!(l, lang::Lang::De | lang::Lang::Fr | lang::Lang::Ru) { &[[1280.0, 800.0], [800.0, 520.0]] } else { &[[1280.0, 800.0]] };
        for &size in sizes {
            snap(size, egui::Theme::Dark);
            let mut h = harness(size, egui::Theme::Dark, 1.0);
            let shot = saver(size, egui::Theme::Dark, 1.0);
            h.state_mut().page = true;
            for section in 2..=6 {
                h.state_mut().section = section;
                shot(&mut h, &format!("09-ayarlar-{section}"));
            }
            h.state_mut().section = 1;
            h.state_mut().settings.language = Some(l);
            h.run();
            h.get_by_role_and_label(egui::Role::Button, l.name()).click();
            shot(&mut h, "09g-ayarlar-dil");
            h.key_press(Key::Escape);
            (h.state_mut().page, h.state_mut().status) = (false, t("Güncelleme hazır, bir sonraki açılışta kullanılacak").to_owned());
            shot(&mut h, "01c-ana-sayfa-guncelleme");
        }
        // Narrower than 720: the settings menu folds to icons.
        let mut h = harness([640.0, 520.0], egui::Theme::Dark, 1.0);
        (h.state_mut().page, h.state_mut().section) = (true, 4);
        saver([640.0, 520.0], egui::Theme::Dark, 1.0)(&mut h, "09e-ayarlar-dar");
    }
    lang::set(None);
}

/// Every Segoe Fluent Icons glyph the UI uses, with its code point: a missing one shows as an empty box.
fn icons() {
    const USED: &str = "E70F E7AD E74D E72B E7A7 E7A6 E74E E7A8 E706 E790 E7B3 E710 E738 E76B E76C E8E5 E8D2 E91B E9A6 E740 E73F E713 \
                        E73E E70D E7E8 E8B7 E945 E714 E71B E721 E770 E8A7 E71E E737 E7F4 E768 E769 E767 E74F ED1E E8D6 E80F E711 EA3A \
                        E80A E783 E946 E892 E893 ED3C ED3D E8EE E8ED E8B1 E993 E994 E995 E7F0 E712 EC4A E916 E7AC E90F E8FB E722 \
                        E838 E8DA E7C3 E9D9 E895 E774 E707";
    let mut h = Harness::builder().with_size([900.0, 520.0]).with_context_setup(|ctx| theme::setup(ctx)).wgpu().build_ui(|ui| {
        Frame::new().fill(theme::of(true).window).inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.set_min_size(vec2(876.0, 496.0));
            egui::Grid::new("simgeler").min_col_width(60.0).show(ui, |ui| {
                for (i, hex) in USED.split_whitespace().enumerate() {
                    let c = char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap();
                    ui.vertical(|ui| {
                        ui.label(RichText::new(c.to_string()).size(22.0));
                        ui.label(RichText::new(hex).size(11.0));
                    });
                    if i % 12 == 11 {
                        ui.end_row();
                    }
                }
            });
            ui.add_space(12.0);
            ui.label(RichText::new("Çalışma şekli · ĞğİıÖöŞşÜüÇç · Görünüm · Işık").font(theme::semibold(20.0)));
            ui.label("Çalışma şekli · ĞğİıÖöŞşÜüÇç · Görünüm · Işık");
            // The other languages' letters and marks, the no-break space between brackets.
            let more = "äöüß ÄÖÜ áéíóúñü ¿¡ ÁÉÍÓÚÑ àâçéèêëîïôùûÿœ ÀÂÇÉÈÊ « » „ “ ’ … [\u{a0}] 58\u{a0}%";
            ui.label(RichText::new(more).font(theme::semibold(20.0)));
            ui.label(more);
        });
    });
    h.run();
    h.render().unwrap().save(Path::new(env!("CARGO_MANIFEST_DIR")).join(r"target\snapshots\00-simgeler.png")).unwrap();
}

#[test]
fn snapshots() {
    icons();
    // One after the other: two wgpu devices rendering in parallel test threads crashed (access violation).
    for theme in [egui::Theme::Dark, egui::Theme::Light] {
        snap([1280.0, 800.0], theme);
        snap([800.0, 520.0], theme);
        scaled(theme);
        narrow(theme);
    }
    settings_page();
    languages();
}
