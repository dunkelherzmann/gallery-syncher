//! The date written inside a photo or video file, read without opening more of the file than needed: EXIF's
//! DateTimeOriginal in JPEG, TIFF-based raws, PNG, WebP and HEIC/HEIF/AVIF; the movie header's creation time in
//! QuickTime and MP4 files.

use chrono::{DateTime, Local, NaiveDateTime};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The capture date inside the file: a photo's as the camera's clock showed it (EXIF has no time zone in most
/// files), a movie's (kept in UTC) in this computer's time zone. `None` when the file has none or can't be read.
pub fn read(path: &Path) -> Option<NaiveDateTime> {
    // A file iCloud keeps only online: reading it would download it, so it waits until it is sent.
    #[cfg(any(windows, target_os = "macos"))]
    if online_only(path) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    let end = meta.len();
    let mut f = File::open(path).ok()?;
    let mut head = [0u8; 12];
    f.read_exact(&mut head).ok()?;
    match head {
        [0xFF, 0xD8, ..] => jpeg(&mut f),
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => tiff(&mut f, 0),
        [0x89, b'P', b'N', b'G', ..] => png(&mut f),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => webp(&mut f, end),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [_, _, _, _, b'm', b'o', b'o', b'v', ..] | [_, _, _, _, b'w', b'i', b'd', b'e', ..] | [_, _, _, _, b'm', b'd', b'a', b't', ..] => {
            isobmff(&mut f, end)
        }
        _ => None,
    }
}

/// True for a file kept online only (iCloud Drive and other cloud folders; "dataless"): reading it would download it.
/// A link is judged by the file it leads to.
#[cfg(target_os = "macos")]
pub(crate) fn online_only(path: &Path) -> bool {
    const SF_DATALESS: u32 = 0x4000_0000;
    #[cfg(test)]
    if tests::STUBBED.with_borrow(|s| s.as_deref() == Some(path)) {
        return true;
    }
    std::fs::metadata(path).is_ok_and(|m| std::os::macos::fs::MetadataExt::st_flags(&m) & SF_DATALESS != 0)
}

/// True for a file kept online only (iCloud for Windows, OneDrive, offline storage): reading it would download it.
#[cfg(windows)]
pub(crate) fn online_only(path: &Path) -> bool {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    // The folder's entry first: it is read without opening the file, and it alone carries "recall on open".
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut entry = WIN32_FIND_DATAW::default();
    let listed = unsafe {
        FindFirstFileW(PCWSTR(wide.as_ptr()), &mut entry).is_ok_and(|h| {
            let _ = FindClose(h);
            recalls(entry.dwFileAttributes)
        })
    };
    // Then the file itself, for a link to an online-only file.
    listed || std::fs::metadata(path).is_ok_and(|m| recalls(m.file_attributes()))
}

#[cfg(windows)]
fn recalls(attributes: u32) -> bool {
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN};
    attributes & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_OFFLINE).0 != 0
}

fn u16_at(b: &[u8], i: usize, le: bool) -> Option<u16> {
    let s: [u8; 2] = b.get(i..i + 2)?.try_into().ok()?;
    Some(if le { u16::from_le_bytes(s) } else { u16::from_be_bytes(s) })
}

fn u32_at(b: &[u8], i: usize, le: bool) -> Option<u32> {
    let s: [u8; 4] = b.get(i..i + 4)?.try_into().ok()?;
    Some(if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })
}

fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: usize) -> Option<Vec<u8>> {
    r.seek(SeekFrom::Start(at)).ok()?;
    let mut v = vec![0u8; len];
    r.read_exact(&mut v).ok()?;
    Some(v)
}

/// EXIF's "2019:08:03 10:20:30".
fn exif_text(b: &[u8]) -> Option<NaiveDateTime> {
    let s = String::from_utf8_lossy(b);
    let s = s.trim_end_matches('\0').trim();
    NaiveDateTime::parse_from_str(s.get(..19)?, "%Y:%m:%d %H:%M:%S").ok()
}

/// The date in a TIFF structure (EXIF) whose header starts at `base`: DateTimeOriginal, then DateTimeDigitized,
/// then the main image's DateTime.
fn tiff<R: Read + Seek>(r: &mut R, base: u64) -> Option<NaiveDateTime> {
    let head = read_at(r, base, 8)?;
    let le = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    if u16_at(&head, 2, le)? != 42 {
        return None;
    }
    // One IFD's ASCII entries we want and the Exif IFD's offset.
    let ifd = |r: &mut R, at: u32| -> Option<(Vec<(u16, Option<NaiveDateTime>)>, Option<u32>)> {
        let n = u16_at(&read_at(r, base + at as u64, 2)?, 0, le)?.min(512) as usize;
        let entries = read_at(r, base + at as u64 + 2, n * 12)?;
        let (mut found, mut exif) = (Vec::new(), None);
        for e in entries.chunks_exact(12) {
            let (tag, kind, count) = (u16_at(e, 0, le)?, u16_at(e, 2, le)?, u32_at(e, 4, le)?);
            match tag {
                0x8769 => exif = u32_at(e, 8, le),
                0x9003 | 0x9004 | 0x0132 if kind == 2 && (19..=64).contains(&count) => {
                    let text = read_at(r, base + u32_at(e, 8, le)? as u64, count as usize);
                    found.push((tag, text.and_then(|t| exif_text(&t))));
                }
                _ => {}
            }
        }
        Some((found, exif))
    };
    let first = u32_at(&head, 4, le)?;
    let (mut found, exif) = ifd(r, first)?;
    if let Some((more, _)) = exif.and_then(|at| ifd(r, at)) {
        found.extend(more);
    }
    [0x9003, 0x9004, 0x0132].into_iter().find_map(|want| found.iter().find(|(t, d)| *t == want && d.is_some()).and_then(|(_, d)| *d))
}

/// JPEG: the APP1 segment that starts "Exif\0\0".
fn jpeg(f: &mut File) -> Option<NaiveDateTime> {
    let mut at = 2u64;
    for _ in 0..64 {
        let m = read_at(f, at, 4)?;
        if m[0] != 0xFF || m[1] == 0xDA || m[1] == 0xD9 {
            return None;
        }
        let len = u16::from_be_bytes([m[2], m[3]]) as u64;
        if m[1] == 0xE1 && read_at(f, at + 4, 6)? == b"Exif\0\0" {
            return tiff(f, at + 10);
        }
        at += 2 + len;
    }
    None
}

/// PNG: the eXIf chunk.
fn png(f: &mut File) -> Option<NaiveDateTime> {
    let mut at = 8u64;
    for _ in 0..4096 {
        let c = read_at(f, at, 8)?;
        let len = u32::from_be_bytes(c[..4].try_into().ok()?) as u64;
        match &c[4..] {
            b"eXIf" => return tiff(f, at + 8),
            b"IEND" => return None,
            _ => at += 12 + len,
        }
    }
    None
}

/// WebP: the EXIF chunk (some writers keep the "Exif\0\0" prefix).
fn webp(f: &mut File, end: u64) -> Option<NaiveDateTime> {
    let mut at = 12u64;
    while at + 8 <= end {
        let c = read_at(f, at, 8)?;
        let len = u32::from_le_bytes(c[4..].try_into().ok()?) as u64;
        if &c[..4] == b"EXIF" {
            let skip = if read_at(f, at + 8, 6)? == b"Exif\0\0" { 6 } else { 0 };
            return tiff(f, at + 8 + skip);
        }
        at += 8 + len + (len & 1);
    }
    None
}

/// The boxes between `start` and `end`: (type, where its contents start, where it ends).
fn boxes<R: Read + Seek>(r: &mut R, start: u64, end: u64) -> Vec<([u8; 4], u64, u64)> {
    let mut out = Vec::new();
    let mut at = start;
    while at + 8 <= end && out.len() < 1024 {
        let Some(h) = read_at(r, at, 8) else { break };
        let kind: [u8; 4] = h[4..8].try_into().unwrap();
        let (size, head) = match u32::from_be_bytes(h[..4].try_into().unwrap()) as u64 {
            0 => (end - at, 8),
            1 => match read_at(r, at + 8, 8) {
                Some(b) => (u64::from_be_bytes(b.try_into().unwrap()), 16),
                None => break,
            },
            s => (s, 8),
        };
        if size < head || at.checked_add(size).is_none_or(|e| e > end) {
            // A box running past the end: keep what fits, for files cut short.
            out.push((kind, at + head, end));
            break;
        }
        out.push((kind, at + head, at + size));
        at += size;
    }
    out
}

fn find<R: Read + Seek>(r: &mut R, start: u64, end: u64, kind: &[u8; 4]) -> Option<(u64, u64)> {
    boxes(r, start, end).into_iter().find(|(k, ..)| k == kind).map(|(_, s, e)| (s, e))
}

/// HEIF/AVIF (EXIF item) and QuickTime/MP4 (movie header).
fn isobmff(f: &mut File, end: u64) -> Option<NaiveDateTime> {
    if let Some((s, e)) = find(f, 0, end, b"moov") {
        if let Some(d) = find(f, s, e, b"mvhd").and_then(|(s, _)| mvhd(f, s)) {
            return Some(d);
        }
    }
    let (s, e) = find(f, 0, end, b"meta")?;
    heif_exif(f, s + 4, e)
}

/// The movie header's creation time: seconds since 1904 in UTC.
fn mvhd(f: &mut File, at: u64) -> Option<NaiveDateTime> {
    let b = read_at(f, at, 12)?;
    let secs = if b[0] == 1 { u64::from_be_bytes(b[4..12].try_into().ok()?) } else { u32::from_be_bytes(b[4..8].try_into().ok()?) as u64 };
    const FROM_1904: i64 = 2_082_844_800;
    if secs == 0 {
        return None;
    }
    let unix = (secs as i64).checked_sub(FROM_1904).filter(|s| *s > 0)?;
    Some(DateTime::from_timestamp(unix, 0)?.with_timezone(&Local).naive_local())
}

/// HEIF: the item whose type is "Exif" (iinf), found through iloc; its data starts with the offset to the TIFF header.
fn heif_exif(f: &mut File, start: u64, end: u64) -> Option<NaiveDateTime> {
    let (is, ie) = find(f, start, end, b"iinf")?;
    let ih = read_at(f, is, 8)?;
    let first = if ih[0] == 0 { is + 6 } else { is + 8 };
    let mut id = None;
    for (k, s, _) in boxes(f, first, ie) {
        if &k != b"infe" {
            continue;
        }
        let b = read_at(f, s, 12)?;
        let (item, kind) = match b[0] {
            2 => (u16::from_be_bytes([b[4], b[5]]) as u32, &b[8..12]),
            3 => (u32::from_be_bytes(b[4..8].try_into().ok()?), &read_at(f, s + 10, 4)?[..]),
            _ => continue,
        };
        if kind == b"Exif" {
            id = Some(item);
            break;
        }
    }
    let id = id?;
    let (ls, le) = find(f, start, end, b"iloc")?;
    let b = read_at(f, ls, le.saturating_sub(ls).min(64 * 1024) as usize)?;
    if b.len() < 6 {
        return None;
    }
    let version = b[0];
    let (off_size, len_size) = ((b[4] >> 4) as usize, (b[4] & 15) as usize);
    let (base_size, index_size) = ((b[5] >> 4) as usize, if version > 0 { (b[5] & 15) as usize } else { 0 });
    let mut i = 6;
    let num = |b: &[u8], i: &mut usize, n: usize| -> Option<u64> {
        let v = b.get(*i..*i + n)?.iter().fold(0u64, |a, x| (a << 8) | *x as u64);
        *i += n;
        Some(v)
    };
    let count = num(&b, &mut i, if version < 2 { 2 } else { 4 })?;
    for _ in 0..count.min(4096) {
        let item = num(&b, &mut i, if version < 2 { 2 } else { 4 })?;
        let method = if version > 0 { num(&b, &mut i, 2)? & 15 } else { 0 };
        i += 2;
        let base = num(&b, &mut i, base_size)?;
        let extents = num(&b, &mut i, 2)?;
        let mut first_extent = None;
        for _ in 0..extents.min(256) {
            num(&b, &mut i, index_size)?;
            let off = num(&b, &mut i, off_size)?;
            let _len = num(&b, &mut i, len_size)?;
            first_extent.get_or_insert(off);
        }
        if item as u32 == id {
            if method != 0 {
                return None;
            }
            let at = base.checked_add(first_extent?)?;
            let skip = u32::from_be_bytes(read_at(f, at, 4)?.try_into().ok()?) as u64;
            return tiff(f, at.checked_add(4 + skip)?);
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};

    // Only macOS itself can mark a file dataless, so a test names the one file that counts as it, on its own thread.
    #[cfg(target_os = "macos")]
    thread_local! { pub(crate) static STUBBED: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) }; }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_online_only_file_gives_no_date() {
        let (_d, p) = write(&exif("2019:08:03 10:20:30", ""));
        assert_eq!(read(&p), Some(when()));
        STUBBED.set(Some(p.clone()));
        assert_eq!(read(&p), None);
    }

    fn when() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2019, 8, 3).unwrap().and_hms_opt(10, 20, 30).unwrap()
    }

    /// Only Windows itself sets the two recall attributes, so they are checked as numbers here.
    #[cfg(windows)]
    #[test]
    fn each_online_only_attribute_counts_and_the_ordinary_ones_do_not() {
        for a in [0x0040_0000, 0x0004_0000, 0x1000, 0x0040_0020] {
            assert!(recalls(a), "{a:#x}");
        }
        // Read-only, hidden, archive, normal, reparse point (a link), pinned ("always keep on this device").
        for a in [0x1, 0x2, 0x20, 0x80, 0x400, 0x0008_0000] {
            assert!(!recalls(a), "{a:#x}");
        }
    }

    /// A little-endian TIFF: IFD0 with DateTime and a pointer to an Exif IFD holding DateTimeOriginal.
    fn exif(original: &str, plain: &str) -> Vec<u8> {
        let mut t = b"II*\0".to_vec();
        t.extend(8u32.to_le_bytes());
        // IFD0 at 8: two entries (DateTime, ExifIFD), next = 0. 2 + 24 + 4 = 30 → ends at 38.
        let exif_at = 38u32;
        let plain_at = exif_at + 2 + 12 + 4; // after the Exif IFD
        let orig_at = plain_at + 20;
        t.extend(2u16.to_le_bytes());
        t.extend(0x0132u16.to_le_bytes());
        t.extend(2u16.to_le_bytes());
        t.extend(20u32.to_le_bytes());
        t.extend(plain_at.to_le_bytes());
        t.extend(0x8769u16.to_le_bytes());
        t.extend(4u16.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(exif_at.to_le_bytes());
        t.extend(0u32.to_le_bytes());
        t.extend(1u16.to_le_bytes());
        t.extend(0x9003u16.to_le_bytes());
        t.extend(2u16.to_le_bytes());
        t.extend(20u32.to_le_bytes());
        t.extend(orig_at.to_le_bytes());
        t.extend(0u32.to_le_bytes());
        for s in [plain, original] {
            let mut b = s.as_bytes().to_vec();
            b.resize(20, 0);
            t.extend(b);
        }
        t
    }

    fn write(bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("f");
        std::fs::write(&p, bytes).unwrap();
        (d, p)
    }

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(body);
        v
    }

    #[test]
    fn jpeg_exif_original_date_wins_over_the_plain_one() {
        let t = exif("2019:08:03 10:20:30", "2020:01:01 00:00:00");
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 4, 0, 0];
        j.extend([0xFF, 0xE1]);
        j.extend(((t.len() + 8) as u16).to_be_bytes());
        j.extend(b"Exif\0\0");
        j.extend(&t);
        j.extend([0xFF, 0xDA, 0, 2]);
        let (_d, p) = write(&j);
        assert_eq!(read(&p), Some(when()));
    }

    #[test]
    fn a_blank_original_date_falls_back_to_the_plain_one() {
        let (_d, p) = write(&exif("0000:00:00 00:00:00", "2019:08:03 10:20:30"));
        assert_eq!(read(&p), Some(when()), "a TIFF-based raw is read from its start");
    }

    #[test]
    fn png_and_webp_exif_chunks() {
        let t = exif("2019:08:03 10:20:30", "");
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
        for (kind, body) in [(b"IHDR", vec![0u8; 13]), (b"eXIf", t.clone()), (b"IEND", vec![])] {
            png.extend((body.len() as u32).to_be_bytes());
            png.extend(kind);
            png.extend(&body);
            png.extend([0; 4]);
        }
        let (_d, p) = write(&png);
        assert_eq!(read(&p), Some(when()));

        let mut chunks = Vec::new();
        for (kind, body) in [(b"VP8X", vec![0u8; 10]), (b"EXIF", [b"Exif\0\0".to_vec(), t].concat())] {
            chunks.extend(kind);
            chunks.extend((body.len() as u32).to_le_bytes());
            chunks.extend(&body);
            if body.len() % 2 == 1 {
                chunks.push(0);
            }
        }
        let mut webp = b"RIFF".to_vec();
        webp.extend(((chunks.len() + 4) as u32).to_le_bytes());
        webp.extend(b"WEBP");
        webp.extend(chunks);
        let (_d2, p) = write(&webp);
        assert_eq!(read(&p), Some(when()));
    }

    #[test]
    fn heic_exif_item_found_through_iinf_and_iloc() {
        let t = exif("2019:08:03 10:20:30", "");
        // Item data: 4-byte offset (6), "Exif\0\0", then the TIFF.
        let mut item = 6u32.to_be_bytes().to_vec();
        item.extend(b"Exif\0\0");
        item.extend(&t);
        let infe = |id: u16, kind: &[u8; 4]| bx(b"infe", &[&[2, 0, 0, 0][..], &id.to_be_bytes(), &[0, 0], kind, b"\0"].concat());
        let iinf = bx(b"iinf", &[&[0, 0, 0, 0, 0, 2][..], &infe(1, b"hvc1"), &infe(7, b"Exif")].concat());
        // iloc v1, offset/length 4 bytes, base 0, index 0; two items, the Exif one's offset patched below.
        let iloc_for = |at: u32| {
            let mut b = vec![1, 0, 0, 0, 0x44, 0x00];
            b.extend(2u16.to_be_bytes());
            for (id, off, len) in [(1u16, 0u32, 0u32), (7, at, item.len() as u32)] {
                b.extend(id.to_be_bytes());
                b.extend([0, 0, 0, 0]); // construction method 0, data reference 0
                b.extend(1u16.to_be_bytes());
                b.extend(off.to_be_bytes());
                b.extend(len.to_be_bytes());
            }
            bx(b"iloc", &b)
        };
        let ftyp = bx(b"ftyp", b"heic\0\0\0\0mif1heic");
        let meta = |at| bx(b"meta", &[&[0, 0, 0, 0][..], &iinf, &iloc_for(at)].concat());
        let at = (ftyp.len() + meta(0).len() + 8) as u32;
        let file = [ftyp, meta(at), bx(b"mdat", &item)].concat();
        let (_d, p) = write(&file);
        assert_eq!(read(&p), Some(when()));
    }

    #[test]
    fn movie_header_creation_time_in_local_time() {
        let unix = Utc.with_ymd_and_hms(2019, 8, 3, 10, 20, 30).unwrap().timestamp();
        let secs = (unix + 2_082_844_800) as u32;
        let mut mvhd = vec![0, 0, 0, 0];
        mvhd.extend(secs.to_be_bytes());
        mvhd.extend([0; 92]);
        let file = [bx(b"ftyp", b"qt  \0\0\0\0qt  "), bx(b"mdat", &[0; 32]), bx(b"moov", &bx(b"mvhd", &mvhd))].concat();
        let (_d, p) = write(&file);
        let local = DateTime::from_timestamp(unix, 0).unwrap().with_timezone(&Local).naive_local();
        assert_eq!(read(&p), Some(local));

        let mut zero = vec![0u8; 100];
        zero[0] = 0;
        let file = [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"moov", &bx(b"mvhd", &zero))].concat();
        let (_d2, p) = write(&file);
        assert_eq!(read(&p), None, "a zero creation time means none");
    }

    #[test]
    fn hostile_heif_boxes_give_no_date_and_never_panic() {
        let infe = bx(b"infe", &[&[2, 0, 0, 0][..], &7u16.to_be_bytes(), &[0, 0], b"Exif", b"\0"].concat());
        let iinf = bx(b"iinf", &[&[0, 0, 0, 0, 0, 1][..], &infe].concat());
        let ftyp = bx(b"ftyp", b"heic\0\0\0\0mif1heic");
        // An empty iloc box.
        let file = [ftyp.clone(), bx(b"meta", &[&[0, 0, 0, 0][..], &iinf, &bx(b"iloc", &[])].concat())].concat();
        let (_d, p) = write(&file);
        assert_eq!(read(&p), None);
        // A box claiming a 64-bit size near u64::MAX.
        let mut huge = vec![0, 0, 0, 1];
        huge.extend(b"meta");
        huge.extend((u64::MAX - 4).to_be_bytes());
        let (_d2, p) = write(&[ftyp.clone(), huge].concat());
        assert_eq!(read(&p), None);
        // An Exif item whose base and offset add past u64::MAX.
        let mut b = vec![1, 0, 0, 0, 0x88, 0x80];
        b.extend(1u16.to_be_bytes());
        b.extend(7u16.to_be_bytes());
        b.extend([0, 0, 0, 0]);
        b.extend(u64::MAX.to_be_bytes());
        b.extend(1u16.to_be_bytes());
        b.extend(u64::MAX.to_be_bytes());
        b.extend(0u64.to_be_bytes());
        let file = [ftyp, bx(b"meta", &[&[0, 0, 0, 0][..], &iinf, &bx(b"iloc", &b)].concat())].concat();
        let (_d3, p) = write(&file);
        assert_eq!(read(&p), None);
    }

    #[test]
    fn other_or_broken_files_have_no_date() {
        for bytes in [&b"plain text, not a picture"[..], &[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF][..], &b"II*\0\xff\xff\xff\xff"[..], &[0, 0, 0, 1, b'f', b't', b'y', b'p', 0, 0, 0, 0][..]] {
            let (_d, p) = write(bytes);
            assert_eq!(read(&p), None);
        }
    }
}
