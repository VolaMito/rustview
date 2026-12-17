//! HEIC, HEIF and AVIF through Windows' own decoders (WIC), which extensions from the Microsoft Store add. COM starts
//! on the decoding thread with the first such file: nothing here runs for other types or at startup.
use crate::lang::t;
use image::RgbaImage;
use std::path::Path;
use windows::Win32::Foundation::{E_OUTOFMEMORY, GENERIC_READ, WINCODEC_ERR_BADIMAGE, WINCODEC_ERR_COMPONENTNOTFOUND, WINCODEC_ERR_IMAGESIZEOUTOFRANGE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{HRESULT, HSTRING};

/// What opens through here (`hif`: Canon's HEIF); `EXTS` in main.rs lists them too.
pub const EXTS: [&str; 4] = ["heic", "heif", "hif", "avif"];

/// Media Foundation's "no decoder for this video format": the HEIF decoder is there, the HEVC or AV1 one is not.
const MF_E_TOPO_CODEC_NOT_FOUND: HRESULT = HRESULT(0xC00D5212_u32 as i32);

pub fn wanted(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTS.iter().any(|w| e.eq_ignore_ascii_case(w)))
}

/// The file's pixels, or why not in the UI language.
pub fn decode(path: &Path) -> Result<RgbaImage, String> {
    pixels(path).map_err(|e| {
        let mut head = [0; 12];
        let _ = std::fs::File::open(path).and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head));
        message(e.code(), &head)
    })
}

fn pixels(path: &Path) -> windows::core::Result<RgbaImage> {
    unsafe {
        // Once per thread; one started already, in either mode, serves as well.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = factory.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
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

/// What the user reads for a failed decode: `code` from WIC, `head` the file's first 12 bytes, where a HEIF file
/// (AVIF too) has its `ftyp` box and brand.
fn message(code: HRESULT, head: &[u8; 12]) -> String {
    let heif = &head[4..8] == b"ftyp";
    let missing = heif && (code == WINCODEC_ERR_COMPONENTNOTFOUND || code == MF_E_TOPO_CODEC_NOT_FOUND);
    match code {
        _ if missing && matches!(&head[8..12], b"avif" | b"avis") => t("Windows'a Microsoft Store'dan \"AV1 Video Extension\" kurulmalı").to_owned(),
        _ if missing => t("Windows'a Microsoft Store'dan \"HEIF Image Extensions\" ve \"HEVC Video Extensions\" kurulmalı").to_owned(),
        WINCODEC_ERR_IMAGESIZEOUTOFRANGE | E_OUTOFMEMORY => t("fotoğraf açılamayacak kadar büyük").to_owned(),
        // Windows' file errors (not found, no access) in Windows' language, as for the other types.
        c if c.0 as u32 >> 16 == 0x8007 => windows::core::Error::from_hresult(c).message(),
        _ => t("dosya bozuk ya da eksik").to_owned(),
    }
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
    fn broken_or_codecless_files_are_worded() {
        let dir = folder("garbage");
        std::fs::write(dir.join("a.heic"), b"not an image at all").unwrap();
        assert_eq!(decode(&dir.join("a.heic")), Err(t("dosya bozuk ya da eksik").to_owned()));
        assert!(decode(&dir.join("yok.heic")).is_err_and(|e| !e.is_empty() && e != t("dosya bozuk ya da eksik")), "Windows' file error");
        let _ = std::fs::remove_dir_all(dir);
        let heic = b"\0\0\0\x18ftypheic";
        let avif = b"\0\0\0\x18ftypavif";
        let (heif_msg, av1_msg) = (message(WINCODEC_ERR_COMPONENTNOTFOUND, heic), message(WINCODEC_ERR_COMPONENTNOTFOUND, avif));
        assert!(heif_msg.contains("HEIF Image Extensions") && heif_msg.contains("HEVC Video Extensions") && av1_msg.contains("AV1 Video Extension"));
        assert_eq!(message(MF_E_TOPO_CODEC_NOT_FOUND, heic), heif_msg, "HEIF decoder there, HEVC missing");
        assert_eq!(message(WINCODEC_ERR_COMPONENTNOTFOUND, b"not a heif!!"), t("dosya bozuk ya da eksik"), "named .heic, but no HEIF");
        assert_eq!(message(WINCODEC_ERR_IMAGESIZEOUTOFRANGE, heic), t("fotoğraf açılamayacak kadar büyük"));
    }

    /// A HEIC made by Windows' own HEIF encoder; Err where the HEIF or HEVC extension is not installed.
    fn encode_heic(path: &Path) -> windows::core::Result<()> {
        // 64×32, red on the left, blue on the right, in BGRA.
        let px: Vec<u8> = (0..64 * 32).flat_map(|i| if i % 64 < 32 { [0, 0, 255, 255] } else { [255, 0, 0, 255] }).collect();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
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
        let _ = std::fs::remove_dir_all(dir);
    }
}
