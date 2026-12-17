//! The EXIF block as a TIFF structure: the camera facts the info panel shows, and the thumbnail link a save drops.
//! A trust boundary: every offset and count is checked, entries per directory are capped, and only the two
//! directories IFD0 points to are visited, so looping offsets cannot loop.

/// Entries read per directory at most; cameras write a few dozen.
const MAX_ENTRIES: usize = 512;

/// A TIFF-headed EXIF block (`II*\0` or `MM\0*`), as the decoders' `exif_metadata` give it.
struct Tiff<'a> {
    b: &'a [u8],
    little: bool,
}

/// One directory entry: its tag, type and count, and where its value starts and its length in bytes (bounds
/// already checked).
struct Entry {
    tag: usize,
    kind: usize,
    count: usize,
    at: usize,
    len: usize,
}

impl<'a> Tiff<'a> {
    fn new(b: &'a [u8]) -> Option<Self> {
        let little = match b.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self { b, little })
    }

    /// The `len`-byte unsigned number at `at`, in the block's byte order.
    fn num(&self, at: usize, len: usize) -> Option<usize> {
        let b = self.b.get(at..at.checked_add(len)?)?;
        Some(b.iter().enumerate().fold(0, |n, (i, &v)| n | (v as usize) << (8 * if self.little { i } else { len - 1 - i })))
    }

    fn ifd0(&self) -> Option<usize> {
        self.num(4, 4)
    }

    /// Where the link to the next directory sits: after the entry count and the 12-byte entries.
    fn link(&self, ifd: usize) -> Option<usize> {
        ifd.checked_add(2 + 12 * self.num(ifd, 2)?)
    }

    /// The readable entries of the directory at `ifd`; one pointing outside the block is skipped.
    fn entries(&self, ifd: usize) -> Vec<Entry> {
        let n = self.num(ifd, 2).unwrap_or(0).min(MAX_ENTRIES);
        (0..n)
            .filter_map(|i| {
                let e = ifd.checked_add(2 + 12 * i)?;
                let (tag, kind, count) = (self.num(e, 2)?, self.num(e + 2, 2)?, self.num(e + 4, 4)?);
                let size: usize = match kind {
                    1 | 2 | 6 | 7 => 1,
                    3 | 8 => 2,
                    4 | 9 => 4,
                    5 | 10 => 8,
                    _ => 0,
                };
                let total = size.checked_mul(count)?;
                let at = if total <= 4 { e + 8 } else { self.num(e + 8, 4)? };
                self.b.get(at..at.checked_add(total)?)?;
                Some(Entry { tag, kind, count, at, len: total })
            })
            .collect()
    }

    fn text(&self, e: &Entry) -> Option<String> {
        (e.kind == 2).then_some(())?;
        // At most what the panel could use, however long the camera says it is.
        let raw = self.b.get(e.at..e.at + e.len.min(256))?;
        let raw = &raw[..raw.iter().position(|&c| c == 0).unwrap_or(raw.len())];
        let s: String = String::from_utf8_lossy(raw).trim().chars().take(100).collect();
        (!s.is_empty()).then_some(s)
    }

    /// A SHORT or LONG value, or an IFD offset (type 13, which some writers use for the GPS and Exif pointers).
    fn int(&self, e: &Entry) -> Option<usize> {
        match e.kind {
            3 => self.num(e.at, 2),
            4 | 13 => self.num(e.at, 4),
            _ => None,
        }
    }

    /// The `i`th unsigned RATIONAL of the entry, as numerator and denominator.
    fn ratio(&self, e: &Entry, i: usize) -> Option<(usize, usize)> {
        (e.kind == 5 && i < e.count).then_some(())?;
        Some((self.num(e.at + 8 * i, 4)?, self.num(e.at + 8 * i + 4, 4)?))
    }

    fn real(&self, e: &Entry, i: usize) -> Option<f64> {
        let (n, d) = self.ratio(e, i)?;
        (d != 0).then(|| n as f64 / d as f64)
    }
}

/// Wipes the camera's pictures of the photo before any edit, where a face blurred or cropped away would still show:
/// IFD1's thumbnail is zeroed and unlinked, the MakerNote (where cameras keep previews of their own) zeroed.
/// None when the block is not readable that far (then it is not kept at all).
pub fn drop_thumbnail(exif: &mut [u8]) -> Option<()> {
    let (ifd0, link, wipe) = {
        let t = Tiff::new(exif)?;
        let ifd0 = t.ifd0()?;
        let link = t.link(ifd0)?;
        let mut wipe = Vec::new();
        if let Some(ifd1) = t.num(link, 4).filter(|&at| at != 0) {
            let e = t.entries(ifd1);
            let int = |tag| e.iter().find(|e| e.tag == tag).and_then(|e| t.int(e));
            if let (Some(at), Some(len)) = (int(0x0201), int(0x0202)) {
                // A thumbnail cut short by the block's end still loses what is there.
                wipe.push(at.min(exif.len())..at.saturating_add(len).min(exif.len()));
            }
        }
        let sub = t.entries(ifd0).iter().find(|e| e.tag == 0x8769).and_then(|e| t.int(e));
        wipe.extend(sub.map(|at| t.entries(at)).unwrap_or_default().iter().filter(|e| e.tag == 0x927C).map(|e| e.at..e.at + e.len));
        (ifd0, link, wipe)
    };
    wipe_outside(exif, wipe, ifd0..link + 4);
    exif.get_mut(link..link.checked_add(4)?)?.fill(0);
    Some(())
}

/// Removes where the photo was taken: the GPS directory's entry count, entries and their values are zeroed. IFD0 keeps
/// its pointer, now to an empty directory, which every reader takes as valid (a zero offset would point at the
/// header). Camera and date stay. None when the block is not readable that far, or the place cannot be wiped for sure
/// (a GPS pointer that cannot be read, a GPS directory over the header or IFD0): then the copy keeps no EXIF at all.
pub fn drop_gps(exif: &mut [u8]) -> Option<()> {
    let (ifd0, link, wipe) = {
        let t = Tiff::new(exif)?;
        let ifd0 = t.ifd0()?;
        let link = t.link(ifd0)?;
        // Looked for in the raw entries: `entries` skips one whose value it cannot place, which is no proof of no GPS.
        if !(0..t.num(ifd0, 2)?).any(|i| t.num(ifd0 + 2 + 12 * i, 2) == Some(0x8825)) {
            return Some(());
        }
        let gps = t.entries(ifd0).iter().find(|e| e.tag == 0x8825).and_then(|e| t.int(e))?;
        let end = t.link(gps)?.min(exif.len());
        let mut wipe: Vec<_> = t.entries(gps).iter().filter(|e| e.len > 4).map(|e| e.at..e.at + e.len).collect();
        wipe.push(gps.min(end)..end);
        (ifd0, link, wipe)
    };
    wipe_outside(exif, wipe, ifd0..link + 4).then_some(())
}

/// Zeroes the ranges, all within `exif`, except any that overlaps the header or IFD0 (`ifd0`, its link included): a
/// crafted offset there would wipe the block's own structure. IFD0 may sit anywhere, the end of the block too. False
/// when one was left.
fn wipe_outside(exif: &mut [u8], ranges: Vec<std::ops::Range<usize>>, ifd0: std::ops::Range<usize>) -> bool {
    let overlaps = |r: &std::ops::Range<usize>, k: &std::ops::Range<usize>| r.start < k.end && k.start < r.end;
    let (n, mut wiped) = (ranges.len(), 0);
    for range in ranges.into_iter().filter(|r| !overlaps(r, &(0..8)) && !overlaps(r, &ifd0)) {
        exif[range].fill(0);
        wiped += 1;
    }
    wiped == n
}

/// What the info panel shows from EXIF, already worded where the wording is not the UI language's.
#[derive(Default, Debug, PartialEq)]
pub struct Facts {
    /// "13.12.2026 15:45", like the rest of the app writes dates.
    pub taken: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    /// "1/125 s"
    pub exposure: Option<String>,
    /// "f/1.8"
    pub aperture: Option<String>,
    pub iso: Option<usize>,
    /// "4.3 mm"
    pub focal: Option<String>,
    pub flash: Option<bool>,
    /// Latitude and longitude in decimal degrees, south and west negative.
    pub gps: Option<(f64, f64)>,
}

/// One decimal, without a trailing ".0".
fn short(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or(s.clone(), str::to_owned)
}

/// EXIF's "YYYY:MM:DD HH:MM:SS" as the app writes dates.
fn date(s: &str) -> Option<String> {
    let n = |r: std::ops::Range<usize>| s.get(r).filter(|p| p.bytes().all(|b| b.is_ascii_digit())).and_then(|p| p.parse::<u32>().ok());
    let (y, mo, d, h, mi) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?);
    (y > 0 && (1..=12).contains(&mo) && (1..=31).contains(&d)).then(|| format!("{d}.{mo:02}.{y} {h:02}:{mi:02}"))
}

/// The facts of a TIFF-headed EXIF block; what cannot be read is left out, the rest still comes.
pub fn read(exif: &[u8]) -> Facts {
    let mut f = Facts::default();
    let Some(t) = Tiff::new(exif) else { return f };
    let Some(ifd0) = t.ifd0() else { return f };
    let (mut make, mut model, mut sub, mut gps) = (None, None, None, None);
    for e in t.entries(ifd0) {
        match e.tag {
            0x010F => make = t.text(&e),
            0x0110 => model = t.text(&e),
            0x8769 => sub = t.int(&e),
            0x8825 => gps = t.int(&e),
            _ => {}
        }
    }
    // The model often starts with the make already ("Canon EOS R6").
    f.camera = match (make, model) {
        (Some(a), Some(m)) if m.to_lowercase().starts_with(&a.to_lowercase()) => Some(m),
        (Some(a), Some(m)) => Some(format!("{a} {m}")),
        (a, m) => a.or(m),
    };
    for e in sub.map(|at| t.entries(at)).unwrap_or_default() {
        match e.tag {
            0x9003 => f.taken = t.text(&e).as_deref().and_then(date),
            0xA434 => f.lens = t.text(&e),
            0x829A => {
                f.exposure = t.ratio(&e, 0).filter(|&(n, d)| n > 0 && d > 0).map(|(n, d)| {
                    if n < d { format!("1/{} s", short(d as f64 / n as f64)) } else { format!("{} s", short(n as f64 / d as f64)) }
                })
            }
            0x829D => f.aperture = t.real(&e, 0).filter(|v| *v > 0.0).map(|v| format!("f/{}", short(v))),
            0x8827 => f.iso = t.int(&e).filter(|&v| v > 0),
            0x920A => f.focal = t.real(&e, 0).filter(|v| *v > 0.0).map(|v| format!("{} mm", short(v))),
            0x9209 => f.flash = t.int(&e).map(|v| v & 1 == 1),
            _ => {}
        }
    }
    let (mut lat, mut lon, mut lat_ref, mut lon_ref) = (None, None, None, None);
    // Cameras write 0/0 for parts they leave out (often the seconds).
    let part = |e: &Entry, i| match t.ratio(e, i)? {
        (0, 0) => Some(0.0),
        _ => t.real(e, i),
    };
    let degrees = |e: &Entry| Some(part(e, 0)? + part(e, 1)? / 60.0 + part(e, 2)? / 3600.0);
    for e in gps.map(|at| t.entries(at)).unwrap_or_default() {
        match e.tag {
            0x0001 => lat_ref = t.text(&e),
            0x0002 => lat = degrees(&e),
            0x0003 => lon_ref = t.text(&e),
            0x0004 => lon = degrees(&e),
            _ => {}
        }
    }
    let sign = |r: &Option<String>, neg: &str| if r.as_deref() == Some(neg) { -1.0 } else { 1.0 };
    // Exactly 0, 0 is a receiver without a fix, not a place in the Atlantic.
    f.gps = lat.zip(lon).filter(|&(a, o)| a.abs() <= 90.0 && o.abs() <= 180.0 && (a, o) != (0.0, 0.0)).map(|(a, o)| (a * sign(&lat_ref, "S"), o * sign(&lon_ref, "W")));
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TIFF block from (tag, type, count, value bytes) directories: IFD0, then the Exif and GPS ones it points
    /// to when given. Values over 4 bytes go after the directories.
    fn block(little: bool, dirs: &[Vec<(u16, u16, u32, Vec<u8>)>]) -> Vec<u8> {
        let u16b = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let u32b = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut out: Vec<u8> = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        out.extend(u32b(8));
        // IFD0 also gets a pointer to each other directory.
        let counts: Vec<usize> = dirs.iter().enumerate().map(|(i, d)| d.len() + if i == 0 { dirs.len() - 1 } else { 0 }).collect();
        let starts: Vec<usize> = counts.iter().scan(8, |at, n| Some(std::mem::replace(at, *at + 2 + 12 * n + 4))).collect();
        let mut extra = starts.last().unwrap() + 2 + 12 * counts.last().unwrap() + 4;
        let mut tail: Vec<u8> = Vec::new();
        for (i, dir) in dirs.iter().enumerate() {
            let mut dir = dir.clone();
            if i == 0 {
                for (j, tag) in [(1, 0x8769u16), (2, 0x8825)] {
                    if let Some(&at) = starts.get(j) {
                        dir.push((tag, 4, 1, u32b(at as u32).to_vec()));
                    }
                }
            }
            out.extend(u16b(dir.len() as u16));
            for (tag, kind, count, value) in &dir {
                out.extend(u16b(*tag));
                out.extend(u16b(*kind));
                out.extend(u32b(*count));
                if value.len() <= 4 {
                    out.extend(value.iter().copied().chain(std::iter::repeat(0)).take(4));
                } else {
                    out.extend(u32b(extra as u32));
                    extra += value.len();
                    tail.extend(value);
                }
            }
            out.extend(u32b(0));
        }
        out.extend(tail);
        out
    }

    fn rationals(little: bool, v: &[(u32, u32)]) -> Vec<u8> {
        v.iter().flat_map(|&(n, d)| if little { [n.to_le_bytes(), d.to_le_bytes()] } else { [n.to_be_bytes(), d.to_be_bytes()] }).flatten().collect()
    }

    fn camera(little: bool) -> Vec<u8> {
        let short = |v: u16| if little { v.to_le_bytes().to_vec() } else { v.to_be_bytes().to_vec() };
        let ifd0 = vec![(0x010F, 2, 6, b"Canon\0".to_vec()), (0x0110, 2, 12, b"Canon EOS R\0".to_vec())];
        let exif = vec![
            (0x829A, 5, 1, rationals(little, &[(1, 125)])),
            (0x829D, 5, 1, rationals(little, &[(18, 10)])),
            (0x8827, 3, 1, short(400)),
            (0x9003, 2, 20, b"2026:12:13 15:45:12\0".to_vec()),
            (0x9209, 3, 1, short(0x19)),
            (0x920A, 5, 1, rationals(little, &[(50, 1)])),
            (0xA434, 2, 12, b"RF50mm F1.8\0".to_vec()),
        ];
        let gps = vec![
            (0x0001, 2, 2, b"S\0".to_vec()),
            (0x0002, 5, 3, rationals(little, &[(33, 1), (51, 1), (3600, 100)])),
            (0x0003, 2, 2, b"W\0".to_vec()),
            (0x0004, 5, 3, rationals(little, &[(151, 1), (12, 1), (0, 1)])),
        ];
        block(little, &[ifd0, exif, gps])
    }

    #[test]
    fn reads_both_byte_orders() {
        for little in [true, false] {
            let f = read(&camera(little));
            assert_eq!(f.camera.as_deref(), Some("Canon EOS R"), "the make is not repeated");
            assert_eq!(f.taken.as_deref(), Some("13.12.2026 15:45"));
            assert_eq!((f.exposure.as_deref(), f.aperture.as_deref(), f.focal.as_deref()), (Some("1/125 s"), Some("f/1.8"), Some("50 mm")));
            assert_eq!((f.iso, f.flash, f.lens.as_deref()), (Some(400), Some(true), Some("RF50mm F1.8")));
            let (lat, lon) = f.gps.unwrap();
            assert!((lat + 33.86).abs() < 1e-9 && (lon + 151.2).abs() < 1e-9, "{lat} {lon}");
        }
    }

    #[test]
    fn broken_blocks_give_what_they_can() {
        let good = camera(true);
        // Every cut of a good block: never a panic, and what is whole is still read.
        for n in 0..good.len() {
            let _ = read(&good[..n]);
        }
        assert_eq!(read(&good[..40]).camera, None);
        assert!(read(&good[..good.len() - 30]).camera.is_some(), "IFD0 whole, values at the end cut");
        for garbage in [&b""[..], b"II*\0", b"MM\0*\xFF\xFF\xFF\xFF", b"Exif\0\0II*\0\x08\0\0\0", &[0xAB; 300]] {
            assert_eq!(read(garbage), Facts::default());
        }
        // The Exif and GPS pointers back at IFD0 itself: read once each, no loop.
        let to_ifd0 = 8u32.to_le_bytes().to_vec();
        let looped = block(true, &[vec![(0x010F, 2, 4, b"Abc\0".to_vec()), (0x8769, 4, 1, to_ifd0.clone()), (0x8825, 4, 1, to_ifd0)]]);
        assert_eq!(read(&looped).camera.as_deref(), Some("Abc"));
        // A count far past the block, an entry count of 65535.
        let mut huge = good.clone();
        huge[8..10].copy_from_slice(&[0xFF, 0xFF]);
        let _ = read(&huge);
    }

    #[test]
    fn thumbnail_link_is_cleared() {
        let mut be = b"MM\0*\0\0\0\x08\0\0\0\0\0\x26".to_vec();
        assert!(drop_thumbnail(&mut be).is_some() && be.ends_with(&[0; 4]));
        for bad in [&b"II*\0\xF0\0\0\0"[..], b"II*\0\x08\0\0\0\x02\0", b"Exif\0\0II*\0\x08\0\0\0\0\0\0\0\0\0", b"", b"II*\0\xFF\xFF\xFF\xFF"] {
            assert!(drop_thumbnail(&mut bad.to_vec()).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn thumbnail_and_maker_note_bytes_are_wiped() {
        for little in [true, false] {
            let u16b = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let u32b = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let ifd0 = vec![(0x010F, 2, 6, b"Canon\0".to_vec())];
            let exif = vec![(0x927C, 7, 8, b"PREVIEW!".to_vec()), (0xA434, 2, 12, b"RF50mm F1.8\0".to_vec())];
            let mut b = block(little, &[ifd0, exif]);
            // IFD1 at the end, linked from IFD0: the thumbnail's offset and length, then its bytes.
            let (ifd1, link) = (b.len(), Tiff::new(&b).unwrap().link(8).unwrap());
            b[link..link + 4].copy_from_slice(&u32b(ifd1 as u32));
            b.extend(u16b(2));
            for (tag, v) in [(0x0201, ifd1 + 2 + 24 + 4), (0x0202, 6)] {
                b.extend(u16b(tag).into_iter().chain(u16b(4)).chain(u32b(1)).chain(u32b(v as u32)));
            }
            b.extend(u32b(0));
            b.extend(b"\xFF\xD8THMB");
            drop_thumbnail(&mut b).unwrap();
            assert!(b.ends_with(&[0; 6]) && b[link..link + 4] == [0; 4], "thumbnail gone and unlinked");
            assert!(!b.windows(8).any(|w| w == b"PREVIEW!"), "maker note gone");
            let f = read(&b);
            assert_eq!((f.camera.as_deref(), f.lens.as_deref()), (Some("Canon"), Some("RF50mm F1.8")), "other tags kept");
        }
        // A thumbnail length past the block's end: what is there goes, no panic.
        let mut b = block(true, &[vec![(0x010F, 2, 6, b"Canon\0".to_vec())]]);
        let (ifd1, link) = (b.len() as u32, Tiff::new(&b).unwrap().link(8).unwrap());
        b[link..link + 4].copy_from_slice(&ifd1.to_le_bytes());
        b.extend([2, 0, 1, 2, 4, 0, 1, 0, 0, 0].iter().chain(&(ifd1 + 30).to_le_bytes()));
        b.extend([2, 2, 4, 0, 1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F, 0, 0, 0, 0, 0xAB, 0xCD]);
        let mut header = b.clone();
        drop_thumbnail(&mut b).unwrap();
        assert!(b.ends_with(&[0, 0]));
        // A thumbnail said to start at the block's own header: left alone.
        let at = header.len() - 18 - 4;
        header[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
        drop_thumbnail(&mut header).unwrap();
        assert!(header.starts_with(b"II*\0\x08\0\0\0") && read(&header).camera.as_deref() == Some("Canon"));
    }

    #[test]
    fn ifd0_at_the_end_still_loses_the_thumbnail() {
        // Header, the thumbnail's bytes, IFD1 pointing at them, then IFD0 (Make "Abc") linking to IFD1: legal TIFF.
        let mut b = b"II*\0\x2c\0\0\0\xFF\xD8THMB".to_vec();
        b.extend([2, 0, 0x01, 0x02, 4, 0, 1, 0, 0, 0, 8, 0, 0, 0, 0x02, 0x02, 4, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b.len(), 0x2c);
        b.extend([1, 0, 0x0F, 0x01, 2, 0, 4, 0, 0, 0, b'A', b'b', b'c', 0, 14, 0, 0, 0]);
        drop_thumbnail(&mut b).unwrap();
        assert_eq!(&b[8..14], &[0; 6], "thumbnail bytes zeroed");
        assert!(b.ends_with(&[0; 4]), "unlinked");
        assert_eq!(read(&b).camera.as_deref(), Some("Abc"), "IFD0 itself untouched");
    }

    #[test]
    fn location_is_dropped_the_rest_kept() {
        for little in [true, false] {
            let mut b = camera(little);
            assert!(read(&b).gps.is_some());
            let before = read(&b);
            drop_gps(&mut b).unwrap();
            let after = read(&b);
            assert_eq!(after.gps, None);
            assert_eq!(after, Facts { gps: None, ..before }, "camera, date and exposure kept");
            // The degrees' bytes themselves are gone, not only unreachable.
            assert!(!b.windows(8).any(|w| w == rationals(little, &[(151, 1)]).as_slice()));
        }
        // No GPS: nothing changes; not a TIFF block: None.
        let mut plain = block(true, &[vec![(0x010F, 2, 6, b"Canon\0".to_vec())]]);
        let copy = plain.clone();
        assert!(drop_gps(&mut plain).is_some() && plain == copy);
        assert!(drop_gps(&mut b"Exif\0\0".to_vec()).is_none());
        // A GPS pointer at the header or at IFD0: left alone, and None, so the copy keeps no EXIF at all.
        for at in [0u32, 8] {
            let mut evil = block(true, &[vec![(0x010F, 2, 4, b"Abc\0".to_vec()), (0x8825, 4, 1, at.to_le_bytes().to_vec())]]);
            assert!(drop_gps(&mut evil).is_none(), "{at}");
            assert!(evil.starts_with(b"II*\0\x08\0\0\0") && read(&evil).camera.as_deref() == Some("Abc"), "{at}");
        }
    }

    #[test]
    fn a_gps_pointer_of_another_type_is_wiped_or_refused() {
        // Rewrites the type and count of IFD0's GPS pointer.
        let retype = |kind: u16, count: u32| {
            let mut b = camera(true);
            let e = {
                let t = Tiff::new(&b).unwrap();
                (0..t.num(8, 2).unwrap()).map(|i| 10 + 12 * i).find(|&e| t.num(e, 2) == Some(0x8825)).unwrap()
            };
            b[e + 2..e + 8].copy_from_slice(&[kind.to_le_bytes().as_slice(), &count.to_le_bytes()].concat());
            b
        };
        // Type 13 (IFD) is a pointer like LONG: the place is found and wiped.
        let mut b = retype(13, 1);
        assert!(read(&b).gps.is_some());
        drop_gps(&mut b).unwrap();
        assert_eq!(read(&b).gps, None);
        assert!(!b.windows(8).any(|w| w == rationals(true, &[(151, 1)]).as_slice()));
        // Not a pointer (UNDEFINED), or a count that puts it outside the block: the tag is there, so None.
        for (kind, count) in [(7, 4), (4, 0x4000_0000)] {
            assert!(drop_gps(&mut retype(kind, count)).is_none(), "{kind} {count}");
        }
    }

    #[test]
    fn gps_zero_parts_and_no_fix() {
        let gps = |lat: &[(u32, u32)], lon: &[(u32, u32)]| {
            read(&block(true, &[vec![], vec![], vec![(0x0002, 5, 3, rationals(true, lat)), (0x0004, 5, 3, rationals(true, lon))]])).gps
        };
        assert_eq!(gps(&[(41, 1), (0, 1), (0, 0)], &[(29, 1), (30, 1), (0, 0)]), Some((41.0, 29.5)), "0/0 seconds count as 0");
        assert_eq!(gps(&[(0, 1), (0, 1), (0, 1)], &[(0, 1), (0, 0), (0, 0)]), None, "0, 0: no fix");
        assert_eq!(gps(&[(41, 0), (0, 1), (0, 1)], &[(29, 1), (0, 1), (0, 1)]), None, "41/0 is no number");
    }

    #[test]
    fn texts_only_from_text_entries_and_capped() {
        let long = [vec![b'A'; 1000], vec![0]].concat();
        assert_eq!(read(&block(true, &[vec![(0x010F, 2, 1001, long.clone())]])).camera, Some("A".repeat(100)));
        assert_eq!(read(&block(true, &[vec![(0x010F, 7, 1001, long)]])).camera, None, "not ASCII");
    }

    #[test]
    fn dates_and_numbers_are_worded() {
        assert_eq!(date("2026:01:05 07:08:09").as_deref(), Some("5.01.2026 07:08"));
        assert_eq!(date("0000:00:00 00:00:00"), None);
        assert_eq!(date("2026:1:5"), None);
        assert_eq!((short(4.33), short(2.0), short(0.5)), ("4.3".to_owned(), "2".to_owned(), "0.5".to_owned()));
    }
}
