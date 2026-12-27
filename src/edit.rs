//! Pure image operations: no UI, so they can be tested.
use crate::lang::k;
use ab_glyph::{Font, FontRef, ScaleFont, point};
use image::{Rgba, RgbaImage, imageops};

/// Light and color sliders. Every field is -100..=100 and 0 leaves the image unchanged.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Adjust {
    pub brightness: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub vignette: f32,
    pub saturation: f32,
    pub warmth: f32,
    pub tint: f32,
}

impl Adjust {
    pub fn apply(&self, img: &mut RgbaImage) {
        if *self == Adjust::default() {
            return;
        }
        let n = |v: f32| v.clamp(-100.0, 100.0) / 100.0;
        // Exposure: ±1 stop on the encoded values; brightness: gamma, so black and white stay put; contrast: ×0.5..×2 around mid gray.
        let (gain, gamma, contrast) = (2f32.powf(n(self.exposure)), 2f32.powf(-n(self.brightness)), 2f32.powf(n(self.contrast)));
        let (hi, sh) = (n(self.highlights), n(self.shadows));
        let lut: [f32; 256] = std::array::from_fn(|i| {
            let x = (i as f32 / 255.0 * gain).min(1.0).powf(gamma);
            let x = ((x - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
            // Bell weights peaking at 1/3 and 2/3; both keep the curve monotonic at ±100.
            (x + sh * x * (1.0 - x) * (1.0 - x) + hi * x * x * (1.0 - x)) * 255.0
        });
        let sat = 1.0 + n(self.saturation);
        let (warm, tint) = (n(self.warmth), n(self.tint));
        let mul = [1.0 + 0.2 * warm, 1.0 - 0.2 * tint, 1.0 - 0.2 * warm];
        let vig = n(self.vignette);
        let target = if vig < 0.0 { 0.0 } else { 255.0 };
        let (cx, cy) = (img.width() as f32 / 2.0, img.height() as f32 / 2.0);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let rgb = [0, 1, 2].map(|i| lut[p.0[i] as usize]);
            let luma = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
            let (dx, dy) = ((x as f32 + 0.5) / cx - 1.0, (y as f32 + 0.5) / cy - 1.0);
            // 0 in the center, 1 in the corners; squared so the middle stays clean.
            let d = (dx * dx + dy * dy) / 2.0;
            let v = vig.abs() * 0.8 * d * d;
            for i in 0..3 {
                let c = (luma + (rgb[i] - luma) * sat) * mul[i];
                p.0[i] = (c + (target - c) * v).clamp(0.0, 255.0).round() as u8;
            }
        }
    }
}

const FILTERS: [&str; 9] = [k("Canlı"), k("Sıcak"), k("Soğuk"), k("Siyah Beyaz"), k("Sepya"), k("Soluk"), k("Dramatik"), k("Mat"), k("Altın")];

/// Names of the ready-made looks (translation keys), in the order `apply_filter` indexes them.
pub fn filter_names() -> &'static [&'static str] {
    &FILTERS
}

/// `strength` is 0..=1: 0 leaves the image unchanged, 1 is the full look.
pub fn apply_filter(img: &mut RgbaImage, index: usize, strength: f32) {
    let d = Adjust::default();
    let look = match index {
        0 => Adjust { contrast: 20.0, saturation: 45.0, shadows: 15.0, ..d },
        1 => Adjust { warmth: 45.0, saturation: 10.0, exposure: 5.0, ..d },
        2 => Adjust { warmth: -45.0, tint: -5.0, contrast: 5.0, ..d },
        3 => Adjust { saturation: -100.0, contrast: 20.0, ..d },
        4 => Adjust { saturation: -100.0, warmth: 70.0, contrast: -10.0, brightness: 5.0, ..d },
        5 => Adjust { contrast: -20.0, saturation: -50.0, brightness: 15.0, ..d },
        6 => Adjust { contrast: 50.0, highlights: -40.0, saturation: -15.0, vignette: -45.0, ..d },
        7 => Adjust { contrast: -30.0, shadows: 25.0, saturation: -10.0, warmth: 10.0, ..d },
        8 => Adjust { warmth: 40.0, tint: 10.0, saturation: 15.0, highlights: -15.0, exposure: 5.0, ..d },
        _ => return,
    };
    let s = strength.min(1.0);
    if !(s > 0.0) {
        return; // also catches NaN
    }
    if s == 1.0 {
        return look.apply(img);
    }
    let orig = img.clone();
    look.apply(img);
    for (p, o) in img.pixels_mut().zip(orig.pixels()) {
        for i in 0..3 {
            p.0[i] = (o.0[i] as f32 + (p.0[i] as f32 - o.0[i] as f32) * s).round() as u8;
        }
    }
}

/// Rotates by -45..=45 degrees and crops to the largest upright rectangle with the original aspect ratio.
/// Positive degrees turn the picture clockwise.
pub fn straighten(img: &RgbaImage, degrees: f32) -> RgbaImage {
    let deg = degrees.clamp(-45.0, 45.0);
    if !(deg.abs() > 0.0) {
        return img.clone(); // also catches NaN
    }
    let (sw, sh) = (img.width() as f32, img.height() as f32);
    let (s, c) = deg.to_radians().sin_cos();
    // Scale at which the centered, rotated rectangle's corners touch the source edges.
    let k = (sw / (sw * c + sh * s.abs())).min(sh / (sw * s.abs() + sh * c));
    let (w, h) = (((sw * k) as u32).max(1), ((sh * k) as u32).max(1));
    RgbaImage::from_fn(w, h, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - w as f32 / 2.0, y as f32 + 0.5 - h as f32 / 2.0);
        bilinear(img, c * dx + s * dy + sw / 2.0 - 0.5, -s * dx + c * dy + sh / 2.0 - 0.5)
    })
}

fn bilinear(img: &RgbaImage, x: f32, y: f32) -> Rgba<u8> {
    let (w, h) = img.dimensions();
    if !(x >= -0.5 && y >= -0.5 && x <= w as f32 - 0.5 && y <= h as f32 - 0.5) {
        return Rgba([0; 4]); // empty corner: only reachable if the crop math is wrong
    }
    let (x, y) = (x.clamp(0.0, (w - 1) as f32), y.clamp(0.0, (h - 1) as f32));
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| img.get_pixel(x, y).0.map(f32::from));
    Rgba(std::array::from_fn(|i| {
        let (top, bottom) = (a[i] + (b[i] - a[i]) * fx, c[i] + (d[i] - c[i]) * fx);
        (top + (bottom - top) * fy).round() as u8
    }))
}

/// `amount` is 0..=100.
pub fn sharpen(img: &mut RgbaImage, amount: f32) {
    let k = amount.min(100.0) / 50.0;
    if !(k > 0.0) {
        return;
    }
    let blur = imageops::fast_blur(img, 1.0);
    for (p, b) in img.pixels_mut().zip(blur.pixels()) {
        for i in 0..3 {
            p.0[i] = (p.0[i] as f32 + (p.0[i] as f32 - b.0[i] as f32) * k).clamp(0.0, 255.0).round() as u8;
        }
    }
}

/// Mosaic over x, y, width, height with square blocks of `block` pixels (for plates and faces).
pub fn pixelate(img: &mut RgbaImage, [x, y, w, h]: [u32; 4], block: u32) {
    if block < 2 {
        return;
    }
    let (x0, y0) = (x.min(img.width()), y.min(img.height()));
    let (x1, y1) = (x0.saturating_add(w).min(img.width()), y0.saturating_add(h).min(img.height()));
    for by in (y0..y1).step_by(block as usize) {
        for bx in (x0..x1).step_by(block as usize) {
            let (ex, ey) = (bx.saturating_add(block).min(x1), by.saturating_add(block).min(y1));
            let mut sum = [0u64; 4];
            for (px, py) in (by..ey).flat_map(|py| (bx..ex).map(move |px| (px, py))) {
                img.get_pixel(px, py).0.iter().zip(&mut sum).for_each(|(v, s)| *s += *v as u64);
            }
            let n = (ex - bx) as u64 * (ey - by) as u64;
            let avg = Rgba(sum.map(|s| ((s + n / 2) / n) as u8));
            for (px, py) in (by..ey).flat_map(|py| (bx..ex).map(move |px| (px, py))) {
                img.put_pixel(px, py, avg);
            }
        }
    }
}

pub fn blur_region(img: &mut RgbaImage, [x, y, w, h]: [u32; 4], sigma: f32) {
    let part = imageops::crop_imm(img, x, y, w, h).to_image();
    imageops::replace(img, &imageops::fast_blur(&part, sigma), x as i64, y as i64);
}

/// Segoe UI from Windows (Turkish letters, nothing to bundle), then the Chinese, Japanese and Korean fonts for what it
/// lacks, the UI language's first as on the screen. None without Segoe UI.
pub fn fonts() -> Option<Vec<FontRef<'static>>> {
    let face = |(file, index)| FontRef::try_from_slice_and_index(crate::theme::mapped(file)?, index).ok();
    let mut cjk = crate::theme::CJK;
    cjk.sort_by_key(|(lang, _)| *lang != crate::lang::current());
    let segoe = face(("segoeui.ttf", 0))?;
    Some(std::iter::once(segoe).chain(cjk.into_iter().filter_map(|(_, [regular, _])| face(regular))).collect())
}

/// ab_glyph sizes text by ascent minus descent; this many em squares are that in `font`.
pub fn height_em(font: &impl Font) -> f32 {
    font.height_unscaled() / font.units_per_em().unwrap_or(1.0)
}

/// Draws one line of text whose top-left corner is (x, y) and whose line height is `px`, each letter in the first of
/// `fonts` that has it: on the first font's baseline and at its em size.
pub fn draw_text(img: &mut RgbaImage, fonts: &[impl Font], text: &str, x: f32, y: f32, px: f32, color: [u8; 3]) {
    let Some(first) = fonts.first() else { return };
    let baseline = y + first.as_scaled(px).ascent();
    let (mut pen, mut prev) = (x, None);
    for ch in text.chars() {
        let at = fonts.iter().position(|f| f.glyph_id(ch).0 != 0).unwrap_or(0);
        let (font, px) = (&fonts[at], px * height_em(&fonts[at]) / height_em(first));
        let scaled = font.as_scaled(px);
        let id = scaled.glyph_id(ch);
        if let Some((_, prev)) = prev.filter(|(of, _)| *of == at) {
            pen += scaled.kern(prev, id);
        }
        let glyph = id.with_scale_and_position(px, point(pen, baseline));
        pen += scaled.h_advance(id);
        prev = Some((at, id));
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let min = outline.px_bounds().min;
        outline.draw(|gx, gy, cover| {
            let (px, py) = (min.x as i64 + gx as i64, min.y as i64 + gy as i64);
            if px < 0 || py < 0 || px >= img.width() as i64 || py >= img.height() as i64 {
                return;
            }
            let p = img.get_pixel_mut(px as u32, py as u32);
            for i in 0..3 {
                p.0[i] = (p.0[i] as f32 + (color[i] as f32 - p.0[i] as f32) * cover) as u8;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checker() -> RgbaImage {
        RgbaImage::from_fn(40, 30, |x, y| if (x + y) % 2 == 0 { Rgba([200, 40, 90, 255]) } else { Rgba([10, 220, 30, 255]) })
    }

    #[test]
    fn blur_touches_only_the_region() {
        let mut img = checker();
        blur_region(&mut img, [10, 10, 10, 10], 3.0);
        assert_eq!(img.dimensions(), (40, 30));
        assert_eq!(img.get_pixel(0, 0), checker().get_pixel(0, 0));
        assert_eq!(img.get_pixel(25, 25), checker().get_pixel(25, 25));
        assert_ne!(img.get_pixel(15, 15), checker().get_pixel(15, 15));
    }

    #[test]
    fn text_draws_and_survives_the_edges() {
        let Some(fonts) = fonts() else { return };
        let mut img = RgbaImage::from_pixel(60, 30, Rgba([0, 0, 0, 255]));
        draw_text(&mut img, &fonts, "Şğı", 2.0, 2.0, 20.0, [255, 255, 255]);
        assert!(img.pixels().any(|p| p.0[0] > 200));
        // Mostly outside the image: must clip, not panic.
        draw_text(&mut img, &fonts, "taşan uzun yazı", -30.0, 20.0, 40.0, [255, 0, 0]);
    }

    #[test]
    fn letters_segoe_lacks_come_from_the_cjk_fonts() {
        let Some(fonts) = fonts().filter(|f| f.len() == 4) else { return };
        let draw = |text: &str, fonts: &[FontRef]| {
            let mut img = RgbaImage::from_pixel(120, 40, Rgba([0, 0, 0, 255]));
            draw_text(&mut img, fonts, text, 2.0, 2.0, 32.0, [255, 255, 255]);
            img
        };
        for text in ["写真", "照片", "사진"] {
            // Segoe UI alone gives its empty box.
            assert!(fonts[0].glyph_id(text.chars().next().unwrap()).0 == 0 && draw(text, &fonts) != draw(text, &fonts[..1]), "{text}");
        }
        assert_eq!(draw("Işık", &fonts), draw("Işık", &fonts[..1]), "Segoe UI's own letters stay as they were");
    }

    fn gray(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([120, 120, 120, 200]))
    }

    #[test]
    fn adjust_sliders_go_the_right_way() {
        let mut img = checker();
        Adjust::default().apply(&mut img);
        assert_eq!(img, checker());
        // Only vignette set: the LUT must be the identity, so the center keeps its value.
        let mut img = gray(41, 41);
        Adjust { vignette: -100.0, ..Default::default() }.apply(&mut img);
        assert_eq!(img.get_pixel(20, 20).0, [120, 120, 120, 200]);
        assert!(img.get_pixel(0, 0).0[0] < 60);
        let run = |a: Adjust| {
            let mut img = gray(4, 4);
            a.apply(&mut img);
            img.get_pixel(2, 2).0
        };
        let d = Adjust::default();
        assert!(run(Adjust { exposure: 50.0, ..d })[0] > 120);
        assert!(run(Adjust { brightness: -50.0, ..d })[0] < 120);
        assert!(run(Adjust { shadows: 100.0, ..d })[0] > 120);
        assert!(run(Adjust { highlights: -100.0, ..d })[0] < 120);
        let warm = run(Adjust { warmth: 50.0, ..d });
        assert!(warm[0] > 120 && warm[2] < 120 && warm[3] == 200);
        assert!(run(Adjust { tint: 50.0, ..d })[1] < 120);
        let mut img = checker();
        Adjust { saturation: -100.0, ..d }.apply(&mut img);
        assert!(img.pixels().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]));
        let mut img = checker();
        Adjust { contrast: 100.0, ..d }.apply(&mut img);
        assert!(img.get_pixel(0, 0).0[1] < 40 && img.get_pixel(1, 0).0[1] > 220);
        let mut one = gray(1, 1);
        Adjust { vignette: 100.0, exposure: 100.0, ..d }.apply(&mut one);
    }

    #[test]
    fn filters_blend_and_ignore_bad_indexes() {
        for i in 0..filter_names().len() {
            let mut img = checker();
            apply_filter(&mut img, i, 0.0);
            assert_eq!(img, checker());
            apply_filter(&mut img, i, 1.0);
            assert_ne!(img, checker(), "{}", filter_names()[i]);
            apply_filter(&mut gray(1, 1), i, 0.5);
        }
        let mut img = checker();
        apply_filter(&mut img, filter_names().len(), 1.0);
        assert_eq!(img, checker());
        let bw = filter_names().iter().position(|n| *n == "Siyah Beyaz").unwrap();
        apply_filter(&mut img, bw, 1.0);
        assert!(img.pixels().all(|p| p.0[0] == p.0[1] && p.0[1] == p.0[2]));
        let mut half = checker();
        apply_filter(&mut half, bw, 0.5);
        let p = half.get_pixel(0, 0).0;
        assert!(p[0] > p[1] && p[0] < 200);
    }

    #[test]
    fn straighten_crops_without_empty_corners() {
        assert_eq!(straighten(&checker(), 0.0), checker());
        let src = RgbaImage::from_pixel(400, 300, Rgba([50, 100, 150, 255]));
        for deg in [10.0, -10.0, 45.0, -45.0, 90.0] {
            let out = straighten(&src, deg);
            assert!(out.width() < 400 && out.height() < 300);
            assert!((out.width() as f32 / out.height() as f32 - 4.0 / 3.0).abs() < 0.02);
            assert!(out.pixels().all(|p| p.0 == [50, 100, 150, 255]), "{deg}");
        }
        assert_eq!(straighten(&gray(1, 1), 30.0).dimensions(), (1, 1));
    }

    #[test]
    fn sharpen_boosts_edges_only_when_asked() {
        let edge = RgbaImage::from_fn(20, 20, |x, _| if x < 10 { Rgba([60, 60, 60, 255]) } else { Rgba([180, 180, 180, 255]) });
        let mut img = edge.clone();
        sharpen(&mut img, 0.0);
        assert_eq!(img, edge);
        sharpen(&mut img, 100.0);
        assert!(img.get_pixel(9, 10).0[0] < 60 && img.get_pixel(10, 10).0[0] > 180);
        assert_eq!(img.get_pixel(0, 10).0[0], 60);
        sharpen(&mut gray(1, 1), 100.0);
    }

    #[test]
    fn pixelate_fills_blocks_inside_the_area_only() {
        let mut img = checker();
        pixelate(&mut img, [10, 10, 10, 10], 1);
        assert_eq!(img, checker());
        pixelate(&mut img, [10, 10, 10, 10], 4);
        assert_eq!(img.get_pixel(9, 9), checker().get_pixel(9, 9));
        assert_eq!(img.get_pixel(20, 20), checker().get_pixel(20, 20));
        assert_eq!(img.get_pixel(10, 10), img.get_pixel(13, 13));
        assert_eq!(img.get_pixel(10, 10).0, [105, 130, 60, 255]);
        // Touching and overflowing the border must clamp, not panic.
        pixelate(&mut img, [35, 25, 100, 100], 8);
        pixelate(&mut img, [50, 50, 5, 5], 8);
        pixelate(&mut gray(1, 1), [0, 0, 1, 1], 16);
    }
}
