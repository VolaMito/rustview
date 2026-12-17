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
    Left,
    Right,
    Wallpaper,
    Info,
    Delete,
}

/// Opens the file's folder in Explorer with the file selected. On its own thread: COM there, and Explorer may take a
/// moment. The shell's own call, so commas, spaces and any letters in the path are no concern.
pub fn reveal(path: &Path) {
    let path = HSTRING::from(path.as_os_str());
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
        use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let item = ILCreateFromPathW(&path);
        if !item.is_null() {
            // No children given: `item` is the file itself, which gets selected in its folder.
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
        if com {
            CoUninitialize();
        }
    });
}

/// Windows keeps reading the wallpaper's file: the shown one itself when it is unedited and a type Windows takes,
/// else a copy of what is on screen (`duvar.png`).
fn wallpaper_as_is(path: &Path, edited: bool) -> bool {
    !edited && path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "bmp"].iter().any(|w| e.eq_ignore_ascii_case(w)))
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
        resp.context_menu(|ui| {
            ui.set_min_width(240.0);
            let photo = [(Pick::Copy, t("Kopyala"), t("Ctrl+C"))];
            let both = [(Pick::Path, t("Yolu kopyala"), ""), (Pick::Reveal, t("Klasörde göster"), "")];
            let more = [
                (Pick::SaveAs, t("Farklı kaydet"), t("Ctrl+S")),
                (Pick::Left, t("Sola döndür"), ""),
                (Pick::Right, t("Sağa döndür"), ""),
                (Pick::Wallpaper, t("Duvar kâğıdı yap"), ""),
                (Pick::Info, t("Bilgi"), "I"),
            ];
            let items: Vec<_> = if video { both.to_vec() } else { [&photo[..], &both, &more].concat() };
            for (p, label, key) in items {
                if theme::menu_item(ui, label, None, key).clicked() {
                    pick = Some(p);
                }
            }
            ui.separator();
            if theme::danger_item(ui, t("Sil"), t("Delete")).clicked() {
                pick = Some(Pick::Delete);
            }
        });
        let Some(path) = self.path.clone() else { return };
        match pick {
            Some(Pick::Copy) => self.copy(&resp.ctx),
            Some(Pick::Path) => {
                resp.ctx.copy_text(path.display().to_string());
                self.status = t("Panoya kopyalandı").to_owned();
            }
            Some(Pick::Reveal) => reveal(&path),
            Some(Pick::SaveAs) => self.save_as(),
            Some(Pick::Left) => self.reshape(|img| imageops::rotate270(img)),
            Some(Pick::Right) => self.reshape(|img| imageops::rotate90(img)),
            Some(Pick::Wallpaper) => self.wallpaper(&resp.ctx),
            Some(Pick::Info) => self.details = !self.details,
            Some(Pick::Delete) => self.delete(),
            None => {}
        }
    }

    /// Makes the shown photo the desktop wallpaper, on its own thread (a copy may need writing); a toast says how it
    /// went. Only ever from the user's click: it changes their desktop.
    fn wallpaper(&mut self, ctx: &egui::Context) {
        self.apply_look();
        let (Some(path), Some(img)) = (&self.path, &self.img) else { return };
        let copy = (!wallpaper_as_is(path, !self.undo.is_empty())).then(|| (img.clone(), settings::data_dir().map(|d| d.join("duvar.png"))));
        let (path, ctx) = (path.clone(), ctx.clone());
        let (tx, rx) = mpsc::channel();
        self.wall = Some(rx);
        std::thread::spawn(move || {
            let set = || -> Result<(), String> {
                let file = match copy {
                    None => path,
                    Some((img, out)) => {
                        let out = out.ok_or("%APPDATA%")?;
                        let _ = out.parent().map(std::fs::create_dir_all);
                        img.save(&out).map_err(|e| e.to_string())?;
                        out
                    }
                };
                use windows::Win32::UI::WindowsAndMessaging::*;
                let file = HSTRING::from(file.as_os_str());
                let flags = SPIF_UPDATEINIFILE | SPIF_SENDCHANGE;
                unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(file.as_ptr() as *mut _), flags) }.map_err(|e| e.message())
            };
            let _ = tx.send(match set() {
                Ok(()) => t("Duvar kâğıdı ayarlandı").to_owned(),
                Err(e) => t!("Duvar kâğıdı ayarlanamadı: {}", e),
            });
            ctx.request_repaint();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wallpaper_uses_the_file_only_when_windows_can_keep_it() {
        assert!(wallpaper_as_is(Path::new(r"C:\a\b.JPG"), false) && wallpaper_as_is(Path::new("b.png"), false) && wallpaper_as_is(Path::new("b.bmp"), false));
        assert!(!wallpaper_as_is(Path::new("b.jpg"), true), "edited: the copy shows the edits");
        assert!(!wallpaper_as_is(Path::new("b.webp"), false) && !wallpaper_as_is(Path::new("b.gif"), false) && !wallpaper_as_is(Path::new("b"), false));
        assert!(!wallpaper_as_is(Path::new("b.HEIC"), false) && !wallpaper_as_is(Path::new("b.avif"), false), "a PNG copy");
    }
}
