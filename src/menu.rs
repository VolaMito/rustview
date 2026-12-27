//! The info panel (I) and the right-click menu of a photo or video, with the two things only they do: show the file
//! in Explorer and make it the desktop wallpaper.
use super::*;
use windows::core::HSTRING;

pub const INFO: &str = "\u{E946}";

/// What the right-click menu asked for, done once it is drawn.
#[derive(Clone, Copy)]
enum Pick {
    Copy,
    Path,
    Reveal,
    SaveAs,
    SaveNoGps,
    Print,
    Left,
    Right,
    Wallpaper,
    Info,
    Shot,
    Cut,
    Delete,
}

/// Opens the file's folder in Explorer with the file selected. On its own thread: COM there, and Explorer may take a
/// moment. The shell's own call, so commas, spaces and any letters in the path are no concern.
pub fn reveal(path: &Path) {
    let dir = path.parent().map(Path::to_path_buf);
    let path = HSTRING::from(path.as_os_str());
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
        use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW};
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let item = ILCreateFromPathW(&path);
        if !item.is_null() {
            // No children given: `item` is the file itself, which gets selected in its folder.
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        } else if let Some(dir) = dir.filter(|d| d.is_dir()) {
            // The file is gone meanwhile: its folder at least.
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(dir.as_os_str()), None, None, SW_SHOWNORMAL);
        }
        if com {
            CoUninitialize();
        }
    });
}

/// The latest "Duvar kâğıdı yap" click: an earlier one's thread, still writing, neither sets its picture nor reports.
static WALL_TURN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Held from that check to the wallpaper being set, so a later click cannot set its picture in between.
static WALL_LOCK: Mutex<()> = Mutex::new(());

fn next_turn() -> u64 {
    WALL_TURN.fetch_add(1, Relaxed) + 1
}

fn latest(turn: u64) -> bool {
    WALL_TURN.load(Relaxed) == turn
}

/// One label above its value, which can be selected and copied.
fn row(ui: &mut egui::Ui, label: &str, value: &str) {
    let p = theme::pal(ui);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(label).color(p.text2).size(12.0));
        ui.add(egui::Label::new(RichText::new(value).color(p.text)).wrap().selectable(true));
    });
}

impl App {
    /// The info panel: the file's facts at once, the camera's once their thread has read them.
    pub(super) fn details_panel(&mut self, ui: &mut egui::Ui) {
        let (Some(path), Some(img)) = (self.path.clone(), &self.img) else { return };
        // Read when the panel opens or shows another file, never before: opening a photo never pays for it.
        if self.facts.as_ref().is_none_or(|(p, _)| *p != path) {
            let (cell, file, ctx) = (Arc::new(OnceLock::new()), path.clone(), ui.ctx().clone());
            let out = Arc::clone(&cell);
            std::thread::spawn(move || {
                let _ = out.set(details(&file));
                ctx.request_repaint();
            });
            self.facts = Some((path.clone(), cell));
        }
        let read = self.facts.as_ref().and_then(|(_, c)| c.get());
        let dims = format!("{} × {}", img.width(), img.height());
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = theme::S;
            panel_card(ui, |ui| {
                title(ui, INFO, t("Dosya"));
                row(ui, t("Ad"), &path.file_name().unwrap_or_default().to_string_lossy());
                row(ui, t("Klasör"), &path.parent().map(|d| d.display().to_string()).unwrap_or_default());
                row(ui, t("Dosya boyutu"), &size_text(self.bytes));
                row(ui, t("Ölçüler"), &dims);
                if let Some(m) = read.and_then(|r| r.0.as_deref()) {
                    row(ui, t("Değiştirilme tarihi"), m);
                }
            });
            let Some((_, f)) = read else { return };
            let Some(f) = f else {
                hint(ui, t("Bu dosya türünün kamera bilgisi okunamıyor."));
                return;
            };
            if *f == exif::Facts::default() {
                hint(ui, t("Bu dosyada kamera bilgisi yok."));
                return;
            }
            let flash = f.flash.map(|on| if on { t("Patladı") } else { t("Patlamadı") });
            let iso = f.iso.map(|v| v.to_string());
            let rows = [
                (t("Çekim tarihi"), f.taken.as_deref()),
                (t("Kamera"), f.camera.as_deref()),
                (t("Objektif"), f.lens.as_deref()),
                (t("Pozlama süresi"), f.exposure.as_deref()),
                (t("Diyafram"), f.aperture.as_deref()),
                ("ISO", iso.as_deref()),
                (t("Odak uzaklığı"), f.focal.as_deref()),
                (t("Flaş"), flash),
            ];
            if rows.iter().any(|(_, v)| v.is_some()) {
                panel_card(ui, |ui| {
                    title(ui, "\u{E722}", t("Kamera"));
                    for (label, value) in rows {
                        if let Some(v) = value {
                            row(ui, label, v);
                        }
                    }
                });
            }
            if let Some((lat, lon)) = f.gps {
                panel_card(ui, |ui| {
                    title(ui, "\u{E707}", t("Çekildiği yer"));
                    row(ui, t("Enlem, boylam"), &format!("{lat:.6}, {lon:.6}"));
                });
            }
        });
    }

    /// The right-click menu of the shown file: a photo's in the viewer (editing pans with the right button), a
    /// video's on its picture.
    pub(super) fn file_menu(&mut self, resp: &egui::Response) {
        let video = self.on_video();
        let mut pick = None;
        // In the smallest windows the photo's menu is taller than the window: it scrolls there. As tall as it needs up
        // to that (the minimum too): else it would only get the room below the pointer.
        let room = resp.ctx.content_rect().height() - 2.0 * theme::L;
        let scroll = egui::ScrollArea::vertical().max_height(room).min_scrolled_height(room);
        let open = resp.context_menu(|ui| _ = scroll.show(ui, |ui| {
            ui.set_min_width(240.0);
            let photo = [(Pick::Copy, t("Kopyala"), t("Ctrl+C"))];
            let both = [(Pick::Path, t("Yolu kopyala"), ""), (Pick::Reveal, t("Klasörde göster"), "")];
            let more = [
                (Pick::SaveAs, t("Farklı kaydet…"), t("Ctrl+S")),
                (Pick::SaveNoGps, t("Konumsuz kopya kaydet…"), ""),
                (Pick::Print, t("Yazdır"), t("Ctrl+P")),
                (Pick::Left, t("Sola döndür"), ""),
                (Pick::Right, t("Sağa döndür"), ""),
                (Pick::Wallpaper, t("Duvar kâğıdı yap"), ""),
                (Pick::Info, t("Bilgi"), "I"),
            ];
            // While writing the row is disabled: the write cannot be stopped (see `save_cut`).
            let writing = self.video.cutting.as_ref().is_some_and(|c| c.writing.load(Relaxed));
            let cut = if writing { t("Kesit yazılıyor…") } else if self.video.cutting.is_some() { t("Kesiti iptal et") } else { t("Kesiti kaydet") };
            let clip = [(Pick::Shot, t("Kareyi kaydet"), "S"), (Pick::Cut, cut, "")];
            let items: Vec<_> = if video { [&clip[..], &both].concat() } else { [&photo[..], &both, &more].concat() };
            for (p, label, key) in items {
                if writing && matches!(p, Pick::Cut) {
                    ui.add_enabled_ui(false, |ui| theme::menu_item(ui, label, None, key));
                } else if theme::menu_item(ui, label, None, key).clicked() {
                    pick = Some(p);
                }
            }
            ui.separator();
            if theme::danger_item(ui, t("Sil"), t("Delete")).clicked() {
                pick = Some(Pick::Delete);
            }
        }));
        if open.is_none() {
            self.menu_for = None;
            return;
        }
        // The file the menu opened on: another one shown meanwhile (a slow decode landing) is not what was picked for.
        let opened_on = self.menu_for.get_or_insert_with(|| self.path.clone()).clone();
        let Some(path) = self.path.clone().filter(|p| Some(p) == opened_on.as_ref()) else { return };
        match pick {
            Some(Pick::Copy) => self.copy(&resp.ctx),
            Some(Pick::Path) => {
                resp.ctx.copy_text(path.display().to_string());
                self.status = t("Panoya kopyalandı").to_owned();
            }
            Some(Pick::Reveal) => reveal(&path),
            Some(Pick::SaveAs) => self.save_as(false),
            Some(Pick::SaveNoGps) => self.save_as(true),
            Some(Pick::Print) => self.print(&resp.ctx),
            Some(Pick::Left) => self.reshape(|img| imageops::rotate270(img)),
            Some(Pick::Right) => self.reshape(|img| imageops::rotate90(img)),
            Some(Pick::Wallpaper) => self.wallpaper(&resp.ctx),
            Some(Pick::Info) => self.details = !self.details,
            Some(Pick::Shot) => self.save_frame(),
            Some(Pick::Cut) => self.save_cut(&resp.ctx),
            Some(Pick::Delete) => self.delete(),
            None => {}
        }
    }

    /// Makes what is on screen the desktop wallpaper, on its own thread; a toast says how it went. Always a copy
    /// (`duvar.jpg`), which Windows keeps reading: the file itself may be turned by EXIF, which Windows may ignore.
    /// Only ever from the user's click: it changes their desktop.
    fn wallpaper(&mut self, ctx: &egui::Context) {
        self.apply_look();
        let Some(img) = &self.img else { return };
        let (img, out, ctx, turn) = (img.clone(), settings::data_dir().map(|d| d.join("duvar.jpg")), ctx.clone(), next_turn());
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let set = || -> Result<bool, String> {
                use image::buffer::ConvertBuffer;
                let out = out.ok_or("%APPDATA%")?;
                let _ = out.parent().map(std::fs::create_dir_all);
                // Its own name per click, renamed onto `duvar.jpg` only by the latest.
                let tmp = out.with_extension(format!("{turn}.tmp"));
                let file = std::fs::File::create(&tmp).map(std::io::BufWriter::new).map_err(|e| e.to_string());
                let encoder = file.map(|f| image::codecs::jpeg::JpegEncoder::new_with_quality(f, 95));
                let written = encoder.and_then(|e| ConvertBuffer::<image::RgbImage>::convert(&img).write_with_encoder(e).map_err(|e| e.to_string()));
                // Not held while waiting for an earlier click's thread: a full copy of the photo.
                drop(img);
                let _guard = WALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                if written.is_err() || !latest(turn) {
                    let _ = std::fs::remove_file(&tmp);
                    return written.map(|()| false);
                }
                std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
                use windows::Win32::UI::WindowsAndMessaging::*;
                let file = HSTRING::from(out.as_os_str());
                // The same path again: SPIF_SENDCHANGE makes Windows read the file anew.
                let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
                unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(file.as_ptr() as *mut _), flags) }.map_err(|e| e.message())?;
                Ok(true)
            };
            let said = match set() {
                Ok(false) => return,
                Ok(true) => t("Duvar kâğıdı ayarlandı").to_owned(),
                Err(e) => t!("Duvar kâğıdı ayarlanamadı: {}", e),
            };
            if latest(turn) {
                let _ = tx.send(said);
                ctx.request_repaint();
            }
        });
    }
}

impl App {
    /// Hands the file to Windows' print verb (its photo printing wizard), on its own thread (the shell may take a
    /// moment). A type Windows has no such verb for (WebP) is printed from a PNG copy. It prints the file, so not with
    /// unsaved edits, which would not be on paper. Never from tests or the bench: it opens a dialog.
    pub(super) fn print(&mut self, ctx: &egui::Context) {
        let Some(path) = self.path.clone().filter(|_| self.img.is_some()) else { return };
        if self.modified() {
            self.status = t("Önce kaydet: kaydedilmemiş düzenlemeler yazdırılmaz").to_owned();
            return;
        }
        if cfg!(test) || bench::on() {
            return;
        }
        let (tx, ctx) = (self.news.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            use windows::Win32::Foundation::ERROR_NO_ASSOCIATION;
            use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
            // The shell's verbs may use COM; it asks for an apartment-threaded caller.
            let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let printed = match shell_print(&path) {
                Err(e) if e.code() == ERROR_NO_ASSOCIATION.to_hresult() => {
                    // Decoded again, so the photo is not copied for every print; a panic in there is only a failed print.
                    let copy = std::panic::catch_unwind(|| print_copy(&path, &std::env::temp_dir()));
                    matches!(copy, Ok(Ok(copy)) if shell_print(&copy).is_ok())
                }
                r => r.is_ok(),
            };
            if !printed {
                let _ = tx.send(t("Yazdırılamadı").to_owned());
                ctx.request_repaint();
            }
            if com {
                unsafe { CoUninitialize() };
            }
        });
    }
}

/// The shell's print verb on `path`. No error box of its own: the caller tries again or says so itself.
fn shell_print(path: &Path) -> windows::core::Result<()> {
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};
    let file = HSTRING::from(path.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOASYNC: the calling thread ends right after, so the shell must finish handing over before this returns.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: windows::core::w!("print"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut info) }
}

const PRINT_COPY: &str = "rustview-yazdir-";

/// Writes `path` as a PNG into `dir` for printing: upright, with its color profile, the first frame of an animation.
/// The wizard reads it for as long as it is open and does not say when it is done, so the copy stays; those older than
/// a day are removed here.
fn print_copy(path: &Path, dir: &Path) -> Result<PathBuf, String> {
    let now = std::time::SystemTime::now();
    for old in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let ours = old.file_name().to_str().is_some_and(|n| n.starts_with(PRINT_COPY) && n.ends_with(".png"));
        let age = || old.metadata().and_then(|m| m.modified()).ok().and_then(|m| now.duration_since(m).ok());
        if ours && age().is_some_and(|a| a.as_secs() > 24 * 60 * 60) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    let img = decode(path)?;
    let stamp = now.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let out = dir.join(format!("{PRINT_COPY}{stamp}.png"));
    let written = std::fs::File::create_new(&out).map(std::io::BufWriter::new).map_err(|e| e.to_string()).and_then(|file| {
        img.write_with_encoder(with_metadata(image::codecs::png::PngEncoder::new(file), metadata(path, true).0, None)).map_err(|e| e.to_string())
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    written.map(|()| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_edits_are_not_printed() {
        let mut app = App::new(Loader::new());
        (app.path, app.img) = (Some(PathBuf::from(r"C:\yok\a.jpg")), Some(RgbaImage::new(4, 4)));
        app.undo.push(RgbaImage::new(4, 4));
        app.print(&egui::Context::default());
        assert_eq!(app.status, t("Önce kaydet: kaydedilmemiş düzenlemeler yazdırılmaz"));
        assert!(app.news.1.try_recv().is_err(), "nothing sent to the shell");
    }

    #[test]
    fn a_type_windows_cannot_print_is_copied_to_png() {
        let dir = std::env::temp_dir().join(format!("rustview-yazdirma-ç-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("deniz kenarı.webp");
        let img = RgbaImage::from_fn(6, 4, |x, y| image::Rgba([x as u8 * 40, y as u8 * 60, 90, if x == 0 { 0 } else { 255 }]));
        let file = std::fs::File::create(&src).unwrap();
        img.write_with_encoder(image::codecs::webp::WebPEncoder::new_lossless(file)).unwrap();
        // One copy left from last week, one a wizard may still show, and a file that is not ours.
        let (old, open, other) = (dir.join(format!("{PRINT_COPY}1.png")), dir.join(format!("{PRINT_COPY}2.png")), dir.join("tatil.png"));
        let week = std::time::SystemTime::now() - std::time::Duration::from_secs(7 * 24 * 60 * 60);
        for (path, aged) in [(&old, true), (&open, false), (&other, true)] {
            let file = std::fs::File::create(path).unwrap();
            if aged {
                file.set_modified(week).unwrap();
            }
        }

        let copy = print_copy(&src, &dir).unwrap();
        assert_eq!(copy.extension().unwrap(), "png");
        assert!(decode(&copy).unwrap() == decode(&src).unwrap(), "same pixels, transparency too");
        assert!(!old.exists() && open.exists() && other.exists() && src.exists());

        std::fs::write(&src, b"RIFF bozuk").unwrap();
        let count = || std::fs::read_dir(&dir).unwrap().count();
        let before = count();
        assert!(print_copy(&src, &dir).is_err() && count() == before, "a broken file leaves no copy");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_the_latest_wallpaper_click_counts() {
        let (first, second) = (next_turn(), next_turn());
        assert!(!latest(first) && latest(second));
    }
}
