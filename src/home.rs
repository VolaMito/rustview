//! The home screen, shown when no file is open: open a file, the recently opened ones, and the quick setup card.
//! Windows lets only the user pick default apps (in its Settings), so the card shows which types are already ours.
use super::*;

/// The types the card checks, the most common first.
pub const MAIN: [&str; 11] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "mp4", "mkv", "mov", "webm", "avi"];
const SHOWN: usize = 8;
/// More than shown, so files deleted since do not empty the list.
const KEPT: usize = 30;
use theme::CHECK;
const RING: &str = "\u{EA3A}";
const CLOSE: &str = "\u{E711}";
const VIDEO: &str = "\u{E714}";

/// `%APPDATA%\RustView\son.txt`: one path per line, the newest first.
fn recent_file() -> Option<PathBuf> {
    Some(settings::data_dir()?.join("son.txt"))
}

/// The list with `path` moved to the top, at most `KEPT` lines.
fn push(text: &str, path: &str) -> String {
    let others = text.lines().filter(|l| !l.is_empty() && *l != path);
    std::iter::once(path).chain(others).take(KEPT).map(|l| format!("{l}\n")).collect()
}

/// Notes a file the user opened (not one reached with the arrow keys).
pub fn remember(path: &Path) {
    let (Some(file), Ok(path)) = (recent_file(), std::path::absolute(path)) else { return };
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, push(&text, &path.to_string_lossy()));
}

/// The newest files that still exist. Those on network drives are not looked at: an offline share would freeze the
/// window for many seconds, and opening one that is gone says so anyway.
fn recent() -> Vec<PathBuf> {
    let text = recent_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    text.lines().map(PathBuf::from).filter(|p| remote(p) || p.is_file()).take(SHOWN).collect()
}

/// A UNC path or one on a mapped network drive.
fn remote(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                let root = windows::core::HSTRING::from(format!("{}:\\", d as char));
                // 4 is DRIVE_REMOTE.
                unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&root) == 4 }
            }
            _ => true,
        },
        _ => false,
    }
}

/// The largest picture in the app's icon file (all of them are PNGs, the largest last): sharp at any scale,
/// and a few KB to decode instead of the 1024 px logo.
fn logo_png() -> &'static [u8] {
    static ICO: &[u8] = include_bytes!("../assets/rustview.ico");
    let n = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
    let field = |at: usize| u32::from_le_bytes(ICO[6 + 16 * (n - 1) + at..][..4].try_into().unwrap()) as usize;
    &ICO[field(12)..][..field(8)]
}

/// Opens Windows' default apps page, registering first if needed (it lists only registered apps).
fn make_default(status: &mut String) {
    if register::registered() != Some(true)
        && let Err(e) = register::register()
    {
        *status = t!("Kayıt yapılamadı: {}", e);
        return;
    }
    register::open_default_apps();
}

/// One recent file: its type's icon in a tile, the name, and the folder under it, dimmed. 52 px, the whole row clickable.
fn recent_row(ui: &mut egui::Ui, path: &Path) -> egui::Response {
    let p = theme::pal(ui);
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let dir = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let t = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered());
    ui.painter().rect_filled(rect, theme::R_SMALL, if resp.is_pointer_button_down_on() { p.pressed } else { Color32::TRANSPARENT.lerp_to_gamma(p.hover, t) });
    let tile = Rect::from_center_size(pos2(rect.left() + 28.0, rect.center().y), vec2(36.0, 36.0));
    ui.painter().rect_filled(tile, theme::R_SMALL, p.hover);
    let icon = if video::is_video(path) { VIDEO } else { IMAGE };
    ui.painter().text(tile.center(), egui::Align2::CENTER_CENTER, icon, FontId::proportional(16.0), p.accent);
    let x = tile.right() + theme::M;
    let width = rect.right() - theme::M - x;
    for (text, font, color, y) in [(name, FontId::proportional(14.0), p.text, -9.0), (dir, FontId::proportional(12.0), p.text2, 10.0)] {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos2(x, rect.center().y + y - galley.size().y / 2.0), galley, color);
    }
    resp.on_hover_text(path.display().to_string())
}

/// An extension of the setup card: a green check when it already opens with rustview.
fn chip(ui: &mut egui::Ui, ext: &str, ours: bool) {
    let p = theme::pal(ui);
    let (mark, color) = if ours { (CHECK, p.ok) } else { (RING, p.text3) };
    let text = format!("{mark}  .{ext}");
    let galley = ui.painter().layout_no_wrap(text, FontId::proportional(13.0), if ours { p.text } else { p.text2 });
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 2.0 * theme::M, 28.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, ours, format!(".{ext}")));
    let fill = if ours { color.gamma_multiply(0.12) } else { Color32::TRANSPARENT };
    ui.painter().rect(rect, 14, fill, Stroke::new(1.0, if ours { color.gamma_multiply(0.5) } else { p.border }), StrokeKind::Inside);
    // The mark in its own color: paint the text, then the mark over it.
    let at = pos2(rect.left() + theme::M, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, p.text);
    ui.painter().text(pos2(at.x, rect.center().y), egui::Align2::LEFT_CENTER, mark, FontId::proportional(13.0), color);
}

impl App {
    pub(super) fn home(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = theme::pal(ui);
        let logo = self.logo.get_or_insert_with(|| {
            let img = image::load_from_memory(logo_png()).map(|i| i.into_rgba8()).unwrap_or_default();
            let pixels = ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
            ctx.load_texture("logo", pixels, TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR })
        });
        let logo = egui::Image::new((logo.id(), vec2(56.0, 56.0)));
        let recent = self.recent.get_or_insert_with(recent).clone();
        let card = self.settings.setup_card && {
            let ours = self.defaults.get_or_insert_with(|| MAIN.iter().map(|e| register::is_default(e)).collect());
            !ours.iter().all(|o| *o)
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let width = (ui.available_width() - 2.0 * theme::XL).min(680.0);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - width) / 2.0);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    ui.add_space(if ui.ctx().content_rect().height() > 640.0 { 48.0 } else { theme::XL });
                    egui::Sides::new().height(56.0).show(
                        ui,
                        |ui| {
                            ui.add(logo);
                            ui.add_space(theme::XS);
                            ui.vertical(|ui| {
                                ui.add_space(4.0);
                                ui.label(RichText::new("rustview").font(theme::semibold(26.0)).color(p.text));
                                ui.add_space(-4.0);
                                ui.label(RichText::new(t("Fotoğraf ve video görüntüleyici")).color(p.text2));
                            });
                        },
                        |ui| {
                            if ui.add(Btn::secondary(SETTINGS, t("Ayarlar"))).clicked() {
                                self.page = true;
                                self.status.clear();
                            }
                            if ui.add(Btn::primary(OPEN, t("Aç"))).on_hover_text(t("Fotoğraf ya da video aç (Ctrl+O)")).clicked() {
                                self.pick();
                            }
                        },
                    );
                    if card {
                        ui.add_space(theme::XL);
                        self.setup_card(ui);
                    }
                    if !recent.is_empty() {
                        ui.add_space(theme::XL);
                        egui::Sides::new().show(
                            ui,
                            |ui| ui.label(RichText::new(t("Son açılanlar")).font(theme::semibold(16.0)).color(p.text)),
                            |ui| {
                                let clear = ui.add(Btn::new(theme::Kind::Ghost, "", t("Temizle"))).on_hover_text(t("Listeyi sil (dosyalara dokunulmaz)"));
                                if clear.clicked() {
                                    if let Some(f) = recent_file() {
                                        let _ = std::fs::remove_file(f);
                                    }
                                    self.recent = Some(Vec::new());
                                }
                            },
                        );
                        theme::card(&p).inner_margin(Margin::same(4)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for path in recent {
                                if recent_row(ui, &path).clicked() {
                                    self.record = Some(path.clone());
                                    self.open(path, None);
                                }
                            }
                        });
                    }
                    ui.add_space(theme::L);
                    ui.vertical_centered(|ui| {
                        let drop = format!("{OPEN}   {}", t("Fotoğrafı ya da videoyu bu pencereye sürükleyip bırakarak da açabilirsin."));
                        ui.add(egui::Label::new(RichText::new(drop).color(p.text2).size(12.0)).wrap());
                    });
                    ui.add_space(theme::XL);
                });
            });
        });
    }

    /// Which main types open with rustview, and the way to Windows' page where the user changes that.
    fn setup_card(&mut self, ui: &mut egui::Ui) {
        let ours = self.defaults.clone().unwrap_or_default();
        let p = theme::pal(ui);
        theme::card(&p).inner_margin(Margin::same(theme::L as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Sides::new().show(
                ui,
                |ui| {
                    // "Open with": the card is about which types open in rustview.
                    ui.label(RichText::new("\u{E7AC}").size(18.0).color(p.accent));
                    ui.label(RichText::new(t("Hızlı kurulum")).font(theme::semibold(16.0)).color(p.text));
                },
                |ui| {
                    if icon_button(ui, CLOSE, t("Kartı kapat (Ayarlar'dan yeniden açılır)")) {
                        self.settings.setup_card = false;
                        let _ = self.settings.save();
                    }
                },
            );
            let why = t("rustview'i fotoğraf ve videoların varsayılan uygulaması yap. Yeşil olanlar zaten rustview ile açılıyor.");
            ui.add(egui::Label::new(RichText::new(why).color(p.text2)).wrap());
            ui.add_space(theme::XS);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (ext, on) in MAIN.iter().zip(&ours) {
                    chip(ui, ext, *on);
                }
            });
            ui.add_space(theme::S);
            ui.horizontal(|ui| {
                if ui.add(Btn::primary("\u{E8A7}", t("Varsayılan yap"))).clicked() {
                    make_default(&mut self.status);
                }
                ui.add_space(theme::XS);
                ui.add(egui::Label::new(RichText::new(t("Açılan sayfada her türe tıklayıp rustview'i seç.")).color(p.text2).size(12.0)).wrap());
            });
            if self.first_run {
                let why = t("İlk açılış: Windows varsayılan uygulamayı yalnızca senin seçmene izin verdiği için o sayfa kendiliğinden açıldı.");
                ui.add(egui::Label::new(RichText::new(why).color(p.text2).size(12.0)).wrap());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_list_moves_to_top_and_caps() {
        let text = push("", r"C:\a.jpg");
        let text = push(&text, r"C:\b b.mp4");
        assert_eq!(text, "C:\\b b.mp4\nC:\\a.jpg\n");
        assert_eq!(push(&text, r"C:\a.jpg"), "C:\\a.jpg\nC:\\b b.mp4\n");
        let mut text = String::new();
        for i in 0..40 {
            text = push(&text, &format!(r"C:\{i}.jpg"));
        }
        assert_eq!(text.lines().count(), KEPT);
        assert_eq!(text.lines().next(), Some(r"C:\39.jpg"));
        // Tests have no data folder: nothing is read or written.
        remember(Path::new("x.jpg"));
        assert!(recent().is_empty());
        assert!(remote(Path::new(r"\\sunucu\paylaşım\a.jpg")) && !remote(Path::new(r"C:\a.jpg")) && !remote(Path::new("a.jpg")));
    }

    #[test]
    fn logo_is_the_largest_icon_picture() {
        let img = image::load_from_memory(logo_png()).unwrap();
        assert_eq!((img.width(), img.height()), (256, 256));
    }

    #[test]
    fn card_checks_types_the_app_opens() {
        assert!(MAIN.iter().all(|e| EXTS.contains(e) || video::VIDEO_EXTS.contains(e)));
    }
}
