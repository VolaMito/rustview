//! HEIC, HEIF and AVIF through Windows' own decoders (WIC), which extensions from the Microsoft Store add. COM starts
//! on the decoding thread with the first such file: nothing here runs for other types or at startup.
use crate::lang::t;
use image::RgbaImage;
use std::path::Path;
use windows::Win32::Foundation::{E_OUTOFMEMORY, GENERIC_READ, WINCODEC_ERR_BADIMAGE, WINCODEC_ERR_IMAGESIZEOUTOFRANGE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{HRESULT, HSTRING};

/// What opens through here (`hif`: Canon's HEIF); `EXTS` in main.rs lists them too.
pub const EXTS: [&str; 4] = ["heic", "heif", "hif", "avif"];

pub fn wanted(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|w| e.eq_ignore_ascii_case(w)))
}

/// The file's pixels, or why not in the UI language.
pub fn decode(path: &Path) -> Result<RgbaImage, String> {
    pixels(path).map_err(|e| {
        use std::io::Read;
        let mut head = Vec::new();
        let _ = std::fs::File::open(path).and_then(|f| f.take(64).read_to_end(&mut head));
        let named_avif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("avif"));
        message(e.code(), &head, named_avif, heif_decoder())
    })
}

/// WIC's factory, COM started on this thread first.
fn factory() -> windows::core::Result<IWICImagingFactory> {
    unsafe {
        // Once per thread. Multithreaded: the decoding thread has no message loop, which an apartment-threaded one
        // needs for calls marshalled to it. On the UI thread (a save, "Resim ekle") winit has already made it
        // apartment-threaded; this then fails with RPC_E_CHANGED_MODE and COM goes on in that mode, as it should.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

/// WIC's factory and the file's first frame.
fn open(path: &Path) -> windows::core::Result<(IWICImagingFactory, IWICBitmapFrameDecode)> {
    let factory = factory()?;
    let frame = unsafe { factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)? };
    Ok((factory, frame))
}

/// Whether Windows has a HEIF decoder ("HEIF Image Extensions"); the video codec inside is another extension.
fn heif_decoder() -> bool {
    factory().is_ok_and(|f| unsafe { f.CreateDecoder(&GUID_ContainerFormatHeif, std::ptr::null()) }.is_ok())
}

/// The file's ICC profile, for a save to keep (read then, not when the photo opens); RGB ones only, as `metadata`.
pub fn icc(path: &Path) -> Option<Vec<u8>> {
    unsafe {
        let (factory, frame) = open(path).ok()?;
        let mut n = 0;
        frame.GetColorContexts(&mut [], &mut n).ok()?;
        let mut contexts: Vec<_> = (0..n.min(8)).map(|_| factory.CreateColorContext().ok().map(Some)).collect::<Option<_>>()?;
        frame.GetColorContexts(&mut contexts, &mut n).ok()?;
        let context = contexts.into_iter().flatten().find(|c| c.GetType().is_ok_and(|t| t == WICColorContextProfile))?;
        let (mut buf, mut len) = (vec![0; 4 << 20], 0);
        context.GetProfileBytes(&mut buf, &mut len).ok()?;
        buf.truncate(len as usize);
        Some(buf).filter(|icc| icc.get(16..20) == Some(b"RGB ".as_slice()))
    }
}

fn pixels(path: &Path) -> windows::core::Result<RgbaImage> {
    unsafe {
        let (factory, frame) = open(path)?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h)?;
        if w == 0 || h == 0 {
            return Err(WINCODEC_ERR_BADIMAGE.into());
        }
        // `image`'s 512 MiB limit, as for every other type, before the allocation.
        if w as u64 * h as u64 * 4 > 512 << 20 {
            return Err(WINCODEC_ERR_IMAGESIZEOUTOFRANGE.into());
        }
        let rgba = factory.CreateFormatConverter()?;
        rgba.Initialize(&frame, &GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut buf = vec![0; w as usize * h as usize * 4];
        rgba.CopyPixels(std::ptr::null(), w * 4, &mut buf)?;
        RgbaImage::from_raw(w, h, buf).ok_or(WINCODEC_ERR_BADIMAGE.into())
    }
}

/// What the user reads for a failed decode: `code` from WIC, `head` the file's first bytes, where a HEIF file (AVIF
/// too) has its `ftyp` box. Any other failure of a HEIF file is taken for a missing codec: which code Windows gives
/// depends on which of the extensions is missing. With the HEIF decoder `installed` only the video codec can be
/// missing, or the file is broken: WIC's codes do not tell the two apart.
fn message(code: HRESULT, head: &[u8], named_avif: bool, installed: bool) -> String {
    let avif = named_avif || brands(head).any(|b| b == b"avif" || b == b"avis");
    match code {
        WINCODEC_ERR_IMAGESIZEOUTOFRANGE | E_OUTOFMEMORY => t("fotoğraf açılamayacak kadar büyük").to_owned(),
        // Windows' file errors (not found, no access) in Windows' language, as for the other types.
        c if c.0 as u32 >> 16 == 0x8007 => windows::core::Error::from_hresult(c).message(),
        _ if head.get(4..8) != Some(b"ftyp") => t("dosya bozuk ya da eksik").to_owned(),
        _ if installed && avif => t("dosya bozuk olabilir ya da Windows'ta \"AV1 Video Extension\" eksik").to_owned(),
        _ if installed => t("dosya bozuk olabilir ya da Windows'ta \"HEVC Video Extensions\" eksik").to_owned(),
        _ if avif => t("Windows'a Microsoft Store'dan \"AV1 Video Extension\" kurulmalı").to_owned(),
        _ => t("Windows'a Microsoft Store'dan \"HEIF Image Extensions\" ve \"HEVC Video Extensions\" kurulmalı").to_owned(),
    }
}

/// The brands of the `ftyp` box at the start of `head`: the major one, the minor version, the compatible ones.
fn brands(head: &[u8]) -> impl Iterator<Item = &[u8]> {
    let size = head.get(..4).map_or(0, |s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize);
    head.get(8..size.min(head.len())).unwrap_or_default().chunks_exact(4)
}

/// A HEIF image (HEIC, AVIF and kin) by its `ftyp` brands. MP4, MOV, 3GP and M4A have an `ftyp` box too, with
/// other brands: those are no photo.
pub fn heif(head: &[u8]) -> bool {
    const HEIF: [&[u8]; 12] = [b"heic", b"heix", b"hevc", b"hevx", b"heim", b"heis", b"hevm", b"hevs", b"mif1", b"msf1", b"avif", b"avis"];
    head.get(4..8) == Some(b"ftyp") && brands(head).any(|b| HEIF.contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, GENERIC_WRITE};

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rustview-wic-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_heif_types_come_here() {
        assert!(EXTS.iter().all(|e| crate::EXTS.contains(e)));
        assert!(wanted(Path::new(r"C:\a\b.HEIC")) && wanted(Path::new("b.avif")) && wanted(Path::new("b.hif")));
        assert!(!wanted(Path::new("b.jpg")) && !wanted(Path::new("b.png")) && !wanted(Path::new("heic")));
    }

    #[test]
    fn com_plumbing_gives_the_pixels() {
        // WIC always has PNG: the same path as a HEIC, with a file whose pixels are known exactly.
        let dir = folder("png");
        let src = RgbaImage::from_fn(7, 5, |x, y| image::Rgba([x as u8 * 30, y as u8 * 50, 200, 100 + x as u8 * 20]));
        src.save(dir.join("a.png")).unwrap();
        assert!(decode(&dir.join("a.png")).unwrap() == src);
        // A header claiming 20000×20000 over a few bytes of data: refused before the allocation.
        let ihdr = [&20000u32.to_be_bytes()[..], &20000u32.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
        let zeros = [0x78, 0x01, 0x01, 0x04, 0x00, 0xFB, 0xFF, 0, 0, 0, 0, 0, 0x04, 0x00, 0x01];
        let png = [&b"\x89PNG\r\n\x1a\n"[..], &chunk(b"IHDR", &ihdr), &chunk(b"IDAT", &zeros), &chunk(b"IEND", b"")].concat();
        std::fs::write(dir.join("big.png"), png).unwrap();
        assert_eq!(decode(&dir.join("big.png")), Err(t("fotoğraf açılamayacak kadar büyük").to_owned()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A PNG chunk with its CRC.
    fn chunk(kind: &[u8], data: &[u8]) -> Vec<u8> {
        let body = [kind, data].concat();
        let crc = !body.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ b as u32, |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }));
        [&(data.len() as u32).to_be_bytes()[..], &body, &crc.to_be_bytes()].concat()
    }

    #[test]
    fn the_color_profile_comes_along() {
        use image::ImageEncoder;
        // Windows' own sRGB profile, put into a PNG, which WIC reads through the same calls as a HEIC's.
        let Ok(profile) = std::fs::read(r"C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm") else { return };
        let dir = folder("icc");
        let mut encoder = image::codecs::png::PngEncoder::new(std::fs::File::create(dir.join("a.png")).unwrap());
        encoder.set_icc_profile(profile.clone()).unwrap();
        encoder.write_image(&[9; 4 * 4 * 3], 4, 4, image::ExtendedColorType::Rgb8).unwrap();
        assert!(icc(&dir.join("a.png")) == Some(profile));
        RgbaImage::new(2, 2).save(dir.join("b.png")).unwrap();
        assert_eq!(icc(&dir.join("b.png")), None, "none there");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn broken_or_codecless_files_are_worded() {
        let dir = folder("garbage");
        std::fs::write(dir.join("a.heic"), b"not an image at all").unwrap();
        assert_eq!(decode(&dir.join("a.heic")), Err(t("dosya bozuk ya da eksik").to_owned()));
        assert!(decode(&dir.join("yok.heic")).is_err_and(|e| !e.is_empty() && e != t("dosya bozuk ya da eksik")), "Windows' file error");
        let _ = std::fs::remove_dir_all(dir);
        use windows::Win32::Foundation::{E_ACCESSDENIED, WINCODEC_ERR_COMPONENTNOTFOUND};
        let heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic";
        let missing = |code, head: &[u8], named_avif| message(code, head, named_avif, false);
        let (heif_msg, av1_msg) = (missing(WINCODEC_ERR_COMPONENTNOTFOUND, heic, false), missing(WINCODEC_ERR_COMPONENTNOTFOUND, b"\0\0\0\x0cftypavif", false));
        assert!(heif_msg.contains("HEIF Image Extensions") && heif_msg.contains("HEVC Video Extensions") && av1_msg.contains("AV1 Video Extension"));
        // Whatever Windows says when only the video codec is missing (MF_E_TOPO_CODEC_NOT_FOUND, E_FAIL, …).
        for code in [HRESULT(0xC00D5212_u32 as i32), E_FAIL, WINCODEC_ERR_BADIMAGE] {
            assert_eq!(missing(code, heic, false), heif_msg, "{code:?}");
        }
        assert_eq!(missing(E_FAIL, b"\0\0\0\x18ftypmif1\0\0\0\0mif1avif", false), av1_msg, "AVIF among the compatible brands");
        assert_eq!(missing(E_FAIL, b"\0\0\0\x10ftypmif1\0\0\0\0avif", false), heif_msg, "past the box: not a brand");
        assert_eq!(missing(E_FAIL, heic, true), av1_msg, "named .avif");
        assert_eq!(missing(WINCODEC_ERR_COMPONENTNOTFOUND, b"not a heif!!", false), t("dosya bozuk ya da eksik"), "named .heic, but no HEIF");
        assert_eq!(missing(WINCODEC_ERR_IMAGESIZEOUTOFRANGE, heic, false), t("fotoğraf açılamayacak kadar büyük"));
        assert!(missing(E_ACCESSDENIED, heic, false) != heif_msg, "a file error is told as such");
        // The HEIF decoder there: the file may be broken, or only the video codec is missing.
        let (broken_heic, broken_avif) = (message(E_FAIL, heic, false, true), message(WINCODEC_ERR_BADIMAGE, b"\0\0\0\x0cftypavif", false, true));
        assert_eq!(broken_heic, t("dosya bozuk olabilir ya da Windows'ta \"HEVC Video Extensions\" eksik"));
        assert_eq!(broken_avif, t("dosya bozuk olabilir ya da Windows'ta \"AV1 Video Extension\" eksik"));
        assert!(!broken_heic.contains("Microsoft Store") && broken_heic != heif_msg);
    }

    #[test]
    fn only_heif_brands_are_heif() {
        assert!(heif(b"\0\0\0\x18ftypheic\0\0\0\0mif1heic") && heif(b"\0\0\0\x14ftypmif1\0\0\0\0avif") && heif(b"\0\0\0\x0cftypavis"));
        // MP4, MOV, 3GP, M4A: an `ftyp` box, no photo.
        for video in [&b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2"[..], b"\0\0\0\x14ftypqt  \0\0\0\0qt  ", b"\0\0\0\x10ftyp3gp4\0\0\0\0", b"\0\0\0\x14ftypM4A \0\0\0\0M4A "] {
            assert!(!heif(video), "{video:?}");
        }
        assert!(!heif(b"\0\0\0\x10ftypisom\0\0\0\0heic"), "past the box: not a brand");
        assert!(!heif(b"\xFF\xD8\xFF\xE0heic") && !heif(b""));
    }

    /// A HEIC made by Windows' own HEIF encoder; Err where the HEIF or HEVC extension is not installed.
    fn encode_heic(path: &Path) -> windows::core::Result<()> {
        // 64×32, red on the left, blue on the right, in BGRA.
        let px: Vec<u8> = (0..64 * 32).flat_map(|i| if i % 64 < 32 { [0, 0, 255, 255] } else { [255, 0, 0, 255] }).collect();
        unsafe {
            let f = factory()?;
            let bitmap = f.CreateBitmapFromMemory(64, 32, &GUID_WICPixelFormat32bppBGRA, 64 * 4, &px)?;
            let stream = f.CreateStream()?;
            stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
            let encoder = f.CreateEncoder(&GUID_ContainerFormatHeif, std::ptr::null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let (mut frame, mut options) = (None, None);
            encoder.CreateNewFrame(&mut frame, &mut options)?;
            let frame = frame.ok_or(windows::core::Error::from(E_FAIL))?;
            frame.Initialize(options.as_ref())?;
            frame.WriteSource(&bitmap, std::ptr::null())?;
            frame.Commit()?;
            encoder.Commit()
        }
    }

    #[test]
    fn a_real_heic_opens_where_windows_has_the_codec() {
        let dir = folder("heic");
        let path = dir.join("a.heic");
        if let Err(e) = encode_heic(&path) {
            eprintln!("no HEIF encoder here, skipped: {e}");
            return;
        }
        // Through the viewer's own loader, which picks this module by the extension.
        let (img, ..) = crate::load(&path, false).unwrap();
        assert_eq!(img.dimensions(), (64, 32));
        let near = |p: &image::Rgba<u8>, want: [u8; 3]| p.0.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 40);
        assert!(near(img.get_pixel(4, 16), [255, 0, 0]) && near(img.get_pixel(60, 16), [0, 0, 255]), "{:?} {:?}", img.get_pixel(4, 16), img.get_pixel(60, 16));
        // By its content, also named as a JPEG.
        std::fs::copy(&path, dir.join("b.jpg")).unwrap();
        assert!(crate::load(&dir.join("b.jpg"), false).is_ok_and(|(i, ..)| i == img));
        let _ = std::fs::remove_dir_all(dir);
    }
}
