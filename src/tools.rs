//! The edit panel on the right: the tabs, then each tab's tools in cards.
use super::*;

/// "0" for zero, otherwise with its sign.
fn signed(v: f32) -> String {
    if v.round() == 0.0 { "0".to_owned() } else { format!("{v:+.0}") }
}

/// Whether resizing `from` to `to` may go ahead: the result stays within the decoder's 512 MiB (what every other
/// image here is), and the memory is there, as a failed allocation aborts the process with the edits.
fn fits(from: [u32; 2], to: [u32; 2]) -> bool {
    let pixels = to[0] as usize * to[1] as usize;
    // Besides the result: the undo step's copy of the old image, and Lanczos's f32 copy (16 bytes a pixel) of the old
    // width at the new height.
    let need = pixels * 4 + from[0] as usize * from[1] as usize * 4 + from[0] as usize * to[1] as usize * 16;
    pixels * 4 <= 512 << 20 && Vec::<u8>::new().try_reserve_exact(need).is_ok()
}

/// Apply (primary) and a secondary action side by side, each half the width; which one was clicked.
fn actions(ui: &mut egui::Ui, on: bool, apply: &str, other: &str) -> (bool, bool) {
    let mut clicked = (false, false);
    ui.add_enabled_ui(on, |ui| {
        ui.columns(2, |c| {
            clicked.0 = c[0].vertical_centered_justified(|ui| ui.add(Btn::primary("", apply)).clicked()).inner;
            clicked.1 = c[1].vertical_centered_justified(|ui| ui.add(Btn::secondary("", other)).clicked()).inner;
        });
    });
    clicked
}

impl App {
    pub(super) fn tools(&mut self, ui: &mut egui::Ui) {
        // Everything here must stay narrower than the panel: content that overflows makes egui misplace the panel edge.
        let tabs = [(Tab::Crop, CROP, t("Kırp")), (Tab::Light, LIGHT, t("İyileştir")), (Tab::Filter, PALETTE, t("Filtreler")), (Tab::Blur, BLUR, t("Bulanık")), (Tab::Add, PLUS, t("Ekle"))];
        let items: Vec<(&str, &str)> = tabs.iter().map(|(_, icon, name)| (*icon, *name)).collect();
        let mut at = tabs.iter().position(|(t, _, _)| *t == self.tab).unwrap_or(0);
        if theme::segmented(ui, ui.available_width(), &items, &mut at, true) {
            // A straightened preview has another size, so the other tabs' selections need it applied.
            self.apply_look();
            self.tab = tabs[at].0;
        }
        let before = (self.look, self.strength);
        if self.tab == Tab::Filter {
            // Pinned under the previews, so the strength and Apply stay in reach on a short window or at 150 %.
            let frame = Frame::new().inner_margin(Margin { top: theme::S as i8, bottom: theme::S as i8, ..Default::default() });
            egui::Panel::bottom("filter strength").resizable(false).show_separator_line(false).frame(frame).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = theme::S;
                let on = self.look.filter.is_some();
                ui.add_enabled_ui(on, |ui| panel_card(ui, |ui| slider(ui, t("Yoğunluk"), &mut self.strength, 0.0..=1.0, |v| format!("{:.0}", v * 100.0))));
                match actions(ui, on, t("Uygula"), t("İptal")) {
                    (true, _) => self.apply_look(),
                    (_, true) => self.look.filter = None,
                    _ => {}
                }
            });
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = theme::S;
            let has_sel = self.sel_px().is_some();
            let need_sel = t("Önce fotoğrafın üzerinde sürükleyerek bir alan seç");
            match self.tab {
                Tab::Crop => self.crop_tab(ui),
                Tab::Light => {
                    let a = &mut self.look.adj;
                    panel_card(ui, |ui| {
                        title(ui, LIGHT, t("Işık"));
                        for (name, v) in [
                            (t("Parlaklık"), &mut a.brightness),
                            (t("Pozlama"), &mut a.exposure),
                            (t("Karşıtlık"), &mut a.contrast),
                            (t("Parlak alanlar"), &mut a.highlights),
                            (t("Gölgeler"), &mut a.shadows),
                            (t("Vinyet"), &mut a.vignette),
                        ] {
                            slider(ui, name, v, -100.0..=100.0, signed);
                        }
                    });
                    panel_card(ui, |ui| {
                        title(ui, PALETTE, t("Renk"));
                        for (name, v) in [(t("Doygunluk"), &mut a.saturation), (t("Sıcaklık"), &mut a.warmth), (t("Ton"), &mut a.tint)] {
                            slider(ui, name, v, -100.0..=100.0, signed);
                        }
                    });
                    panel_card(ui, |ui| {
                        title(ui, "\u{E7B3}", t("Ayrıntı"));
                        slider(ui, t("Keskinlik"), &mut self.look.sharp, 0.0..=100.0, |v| format!("{v:.0}"));
                    });
                    hint(ui, t("Çift tıklamak sürgüyü sıfırlar."));
                    let on = self.look.adj != edit::Adjust::default() || self.look.sharp != 0.0;
                    match actions(ui, on, t("Uygula"), t("Sıfırla")) {
                        (true, _) => self.apply_look(),
                        (_, true) => (self.look.adj, self.look.sharp) = (edit::Adjust::default(), 0.0),
                        _ => {}
                    }
                }
                Tab::Filter => {
                    panel_card(ui, |ui| {
                        if let Some(i) = self.swatch_grid(ui) {
                            self.look.filter = i.checked_sub(1);
                        }
                    });
                }
                Tab::Blur => {
                    panel_card(ui, |ui| {
                        title(ui, BLUR, t("Bulanıklaştır"));
                        hint(ui, t("Alan seçersen yalnızca orası, seçmezsen fotoğrafın tümü bulanıklaşır."));
                        slider(ui, t("Güç"), &mut self.blur, 1.0..=40.0, |v| format!("{v:.0}"));
                        let label = if has_sel { t("Seçimi bulanıklaştır") } else { t("Tümünü bulanıklaştır") };
                        if ui.vertical_centered_justified(|ui| ui.add(Btn::secondary("", label))).inner.clicked() {
                            let (sigma, area) = (self.blur, self.sel_px());
                            self.edit(|img| edit::blur_region(img, area.unwrap_or([0, 0, img.width(), img.height()]), sigma));
                        }
                    });
                    panel_card(ui, |ui| {
                        title(ui, "\u{E80A}", t("Mozaik"));
                        hint(ui, t("Plaka ya da yüz gibi seçili alanı karelere böler."));
                        slider(ui, t("Kare boyu"), &mut self.block, 4.0..=80.0, |v| format!("{v:.0} px"));
                        let mosaic = ui.vertical_centered_justified(|ui| ui.add_enabled(has_sel, Btn::secondary("", t("Seçimi mozaikle")))).inner;
                        if mosaic.on_disabled_hover_text(need_sel).clicked()
                            && let Some(area) = self.sel_px()
                        {
                            let block = self.block as u32;
                            self.edit(|img| edit::pixelate(img, area, block));
                        }
                    });
                }
                Tab::Add => {
                    panel_card(ui, |ui| {
                        title(ui, TEXT_ICON, t("Yazı"));
                        hint(ui, t("Önce eklenecek yeri seç. Yazının boyu seçtiğin alanın yüksekliği kadar olur ve eklemeden önce fotoğrafta görünür."));
                        ui.add(egui::TextEdit::singleline(&mut self.text).hint_text(t("Yazı")).desired_width(f32::INFINITY).min_size(vec2(0.0, theme::HIT)));
                        ui.horizontal(|ui| {
                            ui.color_edit_button_srgb(&mut self.color).on_hover_text(t("Yazı rengi"));
                            let add = ui.add_enabled(has_sel && !self.text.is_empty(), Btn::secondary(TEXT_ICON, t("Yazıyı ekle")));
                            if add.on_disabled_hover_text(need_sel).clicked()
                                && let Some([x, y, _, h]) = self.sel_px()
                            {
                                match edit::fonts() {
                                    Some(fonts) => {
                                        let (text, color) = (self.text.clone(), self.color);
                                        self.edit(|img| edit::draw_text(img, &fonts, &text, x as f32, y as f32, h as f32, color));
                                    }
                                    None => self.status = t("Segoe UI yazı tipi bulunamadı").to_owned(),
                                }
                            }
                        });
                    });
                    panel_card(ui, |ui| {
                        title(ui, IMAGE, t("Resim"));
                        hint(ui, t("Seçili alana sığacak biçimde, oranı bozulmadan eklenir."));
                        let add = ui.add_enabled(has_sel, Btn::secondary(IMAGE, t("Resim ekle")));
                        if add.on_disabled_hover_text(need_sel).clicked()
                            && let Some([x, y, w, h]) = self.sel_px()
                            && let Some(path) = rfd::FileDialog::new().add_filter(t("Resim"), &EXTS).pick_file()
                        {
                            // `load`, not `decode`: a decoder panic on a broken file must not take the edits down.
                            match load(&path, false) {
                                Ok((extra, ..)) => {
                                    // Fits inside the selection without stretching.
                                    let extra = DynamicImage::ImageRgba8(extra).resize(w, h, imageops::FilterType::Lanczos3).into_rgba8();
                                    self.edit(|img| imageops::overlay(img, &extra, x as i64, y as i64));
                                }
                                Err(e) => self.status = t!("Açılamadı: {}", e),
                            }
                        }
                    });
                }
            }
            ui.add_space(theme::S);
        });
        if (self.look, self.strength) != before {
            self.preview = None;
        }
    }

    /// The filters as small previews of the photo, three to a row; the index clicked (0 is no filter).
    fn swatch_grid(&mut self, ui: &mut egui::Ui) -> Option<usize> {
        let p = theme::pal(ui);
        let img = self.img.as_ref()?;
        let swatches = self.swatches.get_or_insert_with(|| {
            // Small enough that the nine filters take no noticeable time even on a 24 MP photo's copy.
            let side = img.width().max(img.height()).max(1);
            let small = imageops::thumbnail(img, (img.width() * 192 / side).max(1), (img.height() * 192 / side).max(1));
            (0..=edit::filter_names().len())
                .map(|i| {
                    let mut s = small.clone();
                    if i > 0 {
                        edit::apply_filter(&mut s, i - 1, 1.0);
                    }
                    let pixels = ColorImage::from_rgba_unmultiplied([s.width() as usize, s.height() as usize], s.as_raw());
                    ui.ctx().load_texture(format!("filtre {i}"), pixels, TextureOptions::LINEAR)
                })
                .collect()
        });
        let names: Vec<&str> = std::iter::once(k("Orijinal")).chain(edit::filter_names().iter().copied()).map(t).collect();
        let on = self.look.filter.map_or(0, |f| f + 1);
        let gap = 6.0;
        let w = ((ui.available_width() - 2.0 * gap) / 3.0).floor();
        let mut clicked = None;
        for row in (0..names.len()).collect::<Vec<_>>().chunks(3) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &i in row {
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, w * 0.7 + 22.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == on, names[i]));
                    let pic = Rect::from_min_size(rect.min, vec2(w, w * 0.7));
                    let tex = &swatches[i];
                    // Cover the tile: crop the preview to the tile's shape instead of squashing it.
                    let (tw, th) = (tex.resolution()[0] as f32, tex.resolution()[1] as f32);
                    let k = (pic.width() / tw).max(pic.height() / th);
                    let (u, v) = (pic.width() / (tw * k), pic.height() / (th * k));
                    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(u, v));
                    let t = ui.ctx().animate_bool_responsive(resp.id.with("hover"), resp.hovered());
                    egui::Image::new((tex.id(), pic.size())).uv(uv).corner_radius(theme::R_SMALL).tint(Color32::WHITE.gamma_multiply(1.0 - 0.15 * t)).paint_at(ui, pic);
                    if i == on {
                        ui.painter().rect_stroke(pic, theme::R_SMALL, Stroke::new(2.0, p.accent), StrokeKind::Outside);
                    }
                    let color = if i == on { p.text } else { p.text2 };
                    let label = Rect::from_min_max(pos2(rect.left(), pic.bottom()), rect.max);
                    ui.painter().with_clip_rect(label).text(label.center(), egui::Align2::CENTER_CENTER, names[i], FontId::proportional(12.0), color);
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
        }
        clicked
    }

    fn crop_tab(&mut self, ui: &mut egui::Ui) {
        let pending = self.sel.is_some() || self.look.angle != 0.0;
        panel_card(ui, |ui| {
            title(ui, CROP, t("Kırp ve düzleştir"));
            hint(ui, t("Köşelerden ya da kenarlardan sürükleyerek kırp. Sağ tuşla sürüklemek fotoğrafı kaydırır, Esc seçimi bırakır."));
            slider(ui, t("Düzleştir"), &mut self.look.angle, -45.0..=45.0, |v| format!("{v:.1}°"));
            match actions(ui, pending, t("Kırp"), t("Sıfırla")) {
                (true, _) => {
                    // Straighten first: it rescales the selection to the new size.
                    self.apply_look();
                    if let Some([x, y, w, h]) = self.sel_px() {
                        self.reshape(|img| imageops::crop_imm(img, x, y, w, h).to_image());
                    }
                }
                (_, true) => (self.sel, self.look.angle) = (None, 0.0),
                _ => {}
            }
        });

        let Some(img) = &self.img else { return };
        let now = [img.width(), img.height()];
        panel_card(ui, |ui| {
            title(ui, "\u{E9A6}", t("En boy oranı"));
            if let Some(i) = grid(ui, 3, RATIOS.map(|r| t(r.0)), Some(self.ratio)) {
                self.ratio = i;
                let size = vec2(now[0] as f32, now[1] as f32);
                if let Some(r) = self.aspect(size) {
                    // The largest centered frame of that ratio.
                    let (w, h) = if size.x / size.y > r { (size.y * r, size.y) } else { (size.x, size.x / r) };
                    self.sel = Some(Rect::from_center_size((size / 2.0).to_pos2(), vec2(w, h)));
                }
            }
        });

        panel_card(ui, |ui| {
            title(ui, ROTATE, t("Döndür ve çevir"));
            match grid(ui, 2, [t("Sola döndür"), t("Sağa döndür"), t("Yatay çevir"), t("Dikey çevir")], None) {
                Some(0) => self.reshape(|img| imageops::rotate270(img)),
                Some(1) => self.reshape(|img| imageops::rotate90(img)),
                Some(2) => self.edit(imageops::flip_horizontal_in_place),
                Some(3) => self.edit(imageops::flip_vertical_in_place),
                _ => {}
            }
        });

        panel_card(ui, |ui| {
            title(ui, "\u{E740}", t("Yeniden boyutlandır"));
            let mut size = match self.resize {
                Some((from, size)) if from == now => size,
                _ => now,
            };
            let old = size;
            ui.horizontal(|ui| {
                let field = (ui.available_width() - 24.0) / 2.0 - theme::S;
                ui.add_sized([field, theme::HIT], egui::DragValue::new(&mut size[0]).range(1..=16384).suffix(" px"));
                ui.label(RichText::new("×").color(theme::pal(ui).text2));
                ui.add_sized([field, theme::HIT], egui::DragValue::new(&mut size[1]).range(1..=16384).suffix(" px"));
            });
            let keep = |v: u32, from: u32, to: u32| ((v as f64 * to as f64 / from as f64).round() as u32).clamp(1, 16384);
            if self.lock && size[0] != old[0] {
                size[1] = keep(size[0], now[0], now[1]);
            } else if self.lock && size[1] != old[1] {
                size[0] = keep(size[1], now[1], now[0]);
            }
            let mut percent = size[0] as f32 * 100.0 / now[0] as f32;
            let lock = &mut self.lock;
            egui::Sides::new().show(
                ui,
                |ui| {
                    ui.label(t("Yüzde"));
                    let (pre, post) = lang::percent();
                    let drag = egui::DragValue::new(&mut percent).range(1.0..=400.0).prefix(pre).suffix(post).fixed_decimals(0);
                    if ui.add_sized([64.0, theme::HIT], drag).changed() {
                        size = [keep(percent.round() as u32, 100, now[0]), keep(percent.round() as u32, 100, now[1])];
                    }
                },
                |ui| {
                    let keep_ratio = t("En boy oranını koru");
                    theme::switch(ui, lock, keep_ratio).on_hover_text(keep_ratio);
                    ui.label(RichText::new(t("Oranı koru")).color(theme::pal(ui).text2).size(12.0));
                },
            );
            self.resize = Some((now, size));
            if ui.vertical_centered_justified(|ui| ui.add_enabled(size != now, Btn::secondary("", t("Boyutlandır")))).inner.clicked() {
                if fits(now, size) {
                    self.reshape(|img| imageops::resize(img, size[0], size[1], imageops::FilterType::Lanczos3));
                } else {
                    self.status = t!("Yapılamadı: {}", t("bu boyut çok büyük"));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn resize_stays_within_the_decoder_limit() {
        assert!(super::fits([6000, 4000], [12000, 8000]) && super::fits([100, 100], [8192, 16384]));
        assert!(!super::fits([100, 100], [8193, 16384]) && !super::fits([6000, 4000], [16384, 16384]));
    }
}
