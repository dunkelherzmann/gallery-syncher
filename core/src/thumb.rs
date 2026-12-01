//! Small pictures of assets for the list's hover preview. Each comes from what the system or the source already
//! has: the Mac's ImageIO, AVFoundation and PhotoKit, Windows' shell thumbnails, GNOME's thumbnail cache, Immich's
//! own thumbnail, and the `image` crate for common formats. Nothing is transcoded and nothing outside runs.
//! Every call may take a moment: call it off the UI thread.

use crate::asset::{Asset, Kind, Origin};
use crate::immich::Server;
use std::io::Read;

/// The longest side of a picture, in pixels (twice the preview's size in points, for sharp screens).
pub const SIDE: u32 = 320;
/// A file in a zip archive is read for its picture only up to this size.
const MOST_BYTES: u64 = 50 * 1024 * 1024;

/// A small picture: RGBA rows, top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// True when the colours are already multiplied by alpha (the system's drawing does that).
    pub premultiplied: bool,
}

/// The asset's picture, no wider or taller than `SIDE`, or `None` when none can be had cheaply (a file inside a
/// `.tgz`, a damaged file, a format nothing here can draw). `immich`: the server an Immich asset is on.
pub fn picture(asset: &Asset, immich: Option<&Server>) -> Option<Picture> {
    let p = match &asset.origin {
        Origin::File(path) => system::file(path, asset.kind),
        Origin::Archive(archive, entry) => {
            if asset.kind != Kind::Photo || !archive.to_string_lossy().to_lowercase().ends_with(".zip") {
                return None;
            }
            let f = std::fs::File::open(archive).ok()?;
            let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?;
            let e = zip.by_name(entry).ok()?;
            if e.size() > MOST_BYTES {
                return None;
            }
            let mut bytes = Vec::with_capacity(e.size() as usize);
            e.take(MOST_BYTES).read_to_end(&mut bytes).ok()?;
            system::bytes(&bytes)
        }
        Origin::Immich(id) => system::bytes(&immich?.thumbnail(id).ok()?),
        Origin::Photos(id, _) => system::photos(id),
    }?;
    (p.width > 0 && p.height > 0 && p.rgba.len() == (p.width * p.height * 4) as usize).then_some(p)
}

/// The width and height that fit `w`×`h` inside `SIDE`×`SIDE`, keeping its shape (never larger than it is).
pub fn fit(w: u32, h: u32) -> (u32, u32) {
    if w <= SIDE && h <= SIDE {
        return (w.max(1), h.max(1));
    }
    if w >= h {
        (SIDE, ((h as u64 * SIDE as u64 / w as u64) as u32).max(1))
    } else {
        (((w as u64 * SIDE as u64 / h as u64) as u32).max(1), SIDE)
    }
}

/// Decodes common formats (JPEG, PNG, WebP, GIF, TIFF, BMP) with the `image` crate, turned upright by the
/// file's orientation and made small.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn decode(bytes: &[u8]) -> Option<Picture> {
    use image::ImageDecoder;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let (w, h) = fit(img.width(), img.height());
    let small = if (w, h) == (img.width(), img.height()) { img } else { img.thumbnail(w, h) };
    let rgba = small.to_rgba8();
    Some(Picture { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw(), premultiplied: false })
}

#[cfg(target_os = "macos")]
mod system {
    //! ImageIO for photos (every format the Mac can open, HEIC and RAW included, turned upright), AVFoundation for
    //! a video's first frame, PhotoKit for the Photos library (what is on this Mac only: nothing is downloaded).
    use super::{fit, Picture, SIDE};
    use crate::asset::Kind;
    use block2::RcBlock;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSImage;
    use objc2_av_foundation::{AVAssetImageGenerator, AVURLAsset};
    use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo};
    use objc2_core_media::CMTime;
    use objc2_foundation::{NSArray, NSString, NSURL};
    use objc2_image_io::{kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize, CGImageSource};
    use objc2_photos::{PHAsset, PHImageContentMode, PHImageManager, PHImageRequestOptions, PHImageRequestOptionsDeliveryMode, PHImageRequestOptionsResizeMode};
    use std::path::Path;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn options() -> CFRetained<CFDictionary<CFString, CFType>> {
        let yes = CFBoolean::new(true);
        let side = CFNumber::new_i32(SIDE as i32);
        unsafe {
            CFDictionary::from_slices(
                &[kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize],
                &[yes.as_ref(), yes.as_ref(), side.as_ref()],
            )
        }
    }

    fn from_source(source: &CGImageSource) -> Option<Picture> {
        let opts = options();
        let image = unsafe { source.thumbnail_at_index(0, Some(opts.as_opaque())) }?;
        draw(&image)
    }

    /// Draws a CGImage, made to fit `SIDE`, into RGBA bytes.
    pub(super) fn draw(image: &CGImage) -> Option<Picture> {
        let (w, h) = fit(CGImage::width(Some(image)) as u32, CGImage::height(Some(image)) as u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let space = CGColorSpace::new_device_rgb()?;
        let ctx: CFRetained<CGContext> = unsafe {
            CGBitmapContextCreate(rgba.as_mut_ptr().cast(), w as usize, h as usize, 8, (w * 4) as usize, Some(&space), CGImageAlphaInfo::PremultipliedLast.0)
        }?;
        CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(image));
        drop(ctx);
        Some(Picture { width: w, height: h, rgba, premultiplied: true })
    }

    pub fn file(path: &Path, kind: Kind) -> Option<Picture> {
        // Drawing a file kept online only would download it.
        if crate::media_date::online_only(path) {
            return None;
        }
        autoreleasepool(|_| match kind {
            Kind::Photo => {
                let url = CFURL::from_file_path(path)?;
                let source = unsafe { CGImageSource::with_url(&url, None) }?;
                from_source(&source)
            }
            Kind::Video => video(path),
        })
    }

    pub fn bytes(bytes: &[u8]) -> Option<Picture> {
        autoreleasepool(|_| {
            let data = CFData::from_bytes(bytes);
            let source = unsafe { CGImageSource::with_data(&data, None) }?;
            from_source(&source)
        })
    }

    /// A video's frame a little after its start (the very first is often black), upright, made small.
    fn video(path: &Path) -> Option<Picture> {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        let generator = unsafe { AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset) };
        unsafe {
            generator.setAppliesPreferredTrackTransform(true);
            generator.setMaximumSize(CGSize::new(SIDE as f64, SIDE as f64));
        }
        let (tx, rx) = channel();
        let handler = RcBlock::new(move |image: *mut CGImage, _time: CMTime, _err: *mut objc2_foundation::NSError| {
            let _ = tx.send(unsafe { image.as_ref() }.and_then(draw));
        });
        let at = unsafe { CMTime::with_seconds(0.5, 600) };
        unsafe { generator.generateCGImageAsynchronouslyForTime_completionHandler(at, &handler) };
        rx.recv_timeout(Duration::from_secs(10)).ok().flatten()
    }

    /// The Photos library's own small picture (a video's poster frame too). Only what is on this Mac: a photo kept
    /// only in iCloud gives its small preview, or nothing.
    pub fn photos(id: &str) -> Option<Picture> {
        autoreleasepool(|_| unsafe {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
            let found = PHAsset::fetchAssetsWithLocalIdentifiers_options(&ids, None);
            if found.count() == 0 {
                return None;
            }
            let asset = found.objectAtIndex(0);
            let options = PHImageRequestOptions::new();
            options.setSynchronous(true);
            options.setNetworkAccessAllowed(false);
            options.setDeliveryMode(PHImageRequestOptionsDeliveryMode::HighQualityFormat);
            options.setResizeMode(PHImageRequestOptionsResizeMode::Fast);
            let (tx, rx) = channel();
            let handler = RcBlock::new(move |image: *mut NSImage, _info: *mut objc2_foundation::NSDictionary| {
                let picture = image.as_ref().and_then(|i| i.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None)).and_then(|c| draw(&c));
                let _ = tx.send(picture);
            });
            PHImageManager::defaultManager().requestImageForAsset_targetSize_contentMode_options_resultHandler(
                &asset,
                CGSize::new(SIDE as f64, SIDE as f64),
                PHImageContentMode::AspectFit,
                Some(&options),
                &handler,
            );
            rx.recv_timeout(Duration::from_secs(10)).ok().flatten()
        })
    }
}

#[cfg(target_os = "linux")]
mod system {
    //! The `image` crate for common formats; for videos, HEIC and RAW, the picture GNOME Files already made
    //! (the freedesktop thumbnail cache), when it is there and newer than the file.
    use super::{decode, fit, Picture};
    use crate::asset::Kind;
    use md5::{Digest, Md5};
    use std::path::{Path, PathBuf};

    pub fn file(path: &Path, kind: Kind) -> Option<Picture> {
        if kind == Kind::Photo {
            if let Some(p) = std::fs::read(path).ok().and_then(|b| decode(&b)) {
                return Some(p);
            }
        }
        if let Some(p) = std::env::var_os("HOME").map(PathBuf::from).and_then(|home| cached(&home, path)) {
            return Some(p);
        }
        if kind == Kind::Video {
            return gst::frame(path);
        }
        None
    }

    pub fn bytes(bytes: &[u8]) -> Option<Picture> {
        decode(bytes)
    }

    pub fn photos(_: &str) -> Option<Picture> {
        None
    }

    mod gst {
        //! A video's frame from GStreamer, the system's own media library (in GNOME and in the Flatpak runtime,
        //! with its codecs extension), loaded when first needed: without it, a video keeps its film mark.
        use super::super::{fit, Picture};
        use super::uri;
        use libloading::{Library, Symbol};
        use std::ffi::{c_char, c_int, c_void, CString};
        use std::path::Path;
        use std::sync::OnceLock;

        type P = *mut c_void;
        const SECOND: u64 = 1_000_000_000;
        const STATE_NULL: c_int = 1;
        const STATE_PAUSED: c_int = 3;
        const STATE_CHANGE_FAILURE: c_int = 0;
        const FORMAT_TIME: c_int = 3;
        const SEEK_FLUSH_KEY_UNIT: c_int = 1 | 4;
        const MAP_READ: c_int = 1;

        #[repr(C)]
        struct MapInfo {
            memory: P,
            flags: c_int,
            data: *mut u8,
            size: usize,
            maxsize: usize,
            user_data: [P; 4],
            reserved: [P; 4],
        }

        struct Gst {
            _core: Library,
            _app: Library,
            parse_launch: unsafe extern "C" fn(*const c_char, *mut P) -> P,
            bin_get_by_name: unsafe extern "C" fn(P, *const c_char) -> P,
            set_state: unsafe extern "C" fn(P, c_int) -> c_int,
            get_state: unsafe extern "C" fn(P, *mut c_int, *mut c_int, u64) -> c_int,
            seek_simple: unsafe extern "C" fn(P, c_int, c_int, i64) -> c_int,
            object_unref: unsafe extern "C" fn(P),
            pull_preroll: unsafe extern "C" fn(P, u64) -> P,
            sample_get_buffer: unsafe extern "C" fn(P) -> P,
            sample_get_caps: unsafe extern "C" fn(P) -> P,
            caps_get_structure: unsafe extern "C" fn(P, u32) -> P,
            structure_get_int: unsafe extern "C" fn(P, *const c_char, *mut c_int) -> c_int,
            buffer_map: unsafe extern "C" fn(P, *mut MapInfo, c_int) -> c_int,
            buffer_unmap: unsafe extern "C" fn(P, *mut MapInfo),
            mini_object_unref: unsafe extern "C" fn(P),
        }
        // The functions are plain C entry points, safe to call from any thread.
        unsafe impl Send for Gst {}
        unsafe impl Sync for Gst {}

        fn load() -> Option<Gst> {
            unsafe {
                let core = Library::new("libgstreamer-1.0.so.0").ok()?;
                let app = Library::new("libgstapp-1.0.so.0").ok()?;
                let init: Symbol<unsafe extern "C" fn(*mut c_int, *mut P) -> c_int> = core.get(b"gst_init_check\0").ok()?;
                if init(std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                    return None;
                }
                macro_rules! f {
                    ($lib:expr, $name:literal) => {
                        *$lib.get($name).ok()?
                    };
                }
                Some(Gst {
                    parse_launch: f!(core, b"gst_parse_launch\0"),
                    bin_get_by_name: f!(core, b"gst_bin_get_by_name\0"),
                    set_state: f!(core, b"gst_element_set_state\0"),
                    get_state: f!(core, b"gst_element_get_state\0"),
                    seek_simple: f!(core, b"gst_element_seek_simple\0"),
                    object_unref: f!(core, b"gst_object_unref\0"),
                    pull_preroll: f!(app, b"gst_app_sink_try_pull_preroll\0"),
                    sample_get_buffer: f!(core, b"gst_sample_get_buffer\0"),
                    sample_get_caps: f!(core, b"gst_sample_get_caps\0"),
                    caps_get_structure: f!(core, b"gst_caps_get_structure\0"),
                    structure_get_int: f!(core, b"gst_structure_get_int\0"),
                    buffer_map: f!(core, b"gst_buffer_map\0"),
                    buffer_unmap: f!(core, b"gst_buffer_unmap\0"),
                    mini_object_unref: f!(core, b"gst_mini_object_unref\0"),
                    _core: core,
                    _app: app,
                })
            }
        }

        fn gst() -> Option<&'static Gst> {
            static GST: OnceLock<Option<Gst>> = OnceLock::new();
            GST.get_or_init(load).as_ref()
        }

        /// The frame half a second in (the very first is often black), or the first when the video is shorter,
        /// turned upright, made small.
        pub fn frame(path: &Path) -> Option<Picture> {
            let g = gst()?;
            let path = path.canonicalize().ok()?;
            // `uri` escapes everything a pipeline description could misread (spaces, quotes, `!`).
            let address = uri(&path).replace('!', "%21");
            let line = CString::new(format!(
                "uridecodebin uri={address} ! videoflip video-direction=auto ! videoconvert ! video/x-raw,format=RGBA ! appsink name=sink sync=false max-buffers=1"
            ))
            .ok()?;
            unsafe {
                let pipeline = (g.parse_launch)(line.as_ptr(), std::ptr::null_mut());
                if pipeline.is_null() {
                    return None;
                }
                let sink = (g.bin_get_by_name)(pipeline, c"sink".as_ptr());
                let mut out = None;
                if !sink.is_null() && (g.set_state)(pipeline, STATE_PAUSED) != STATE_CHANGE_FAILURE {
                    let ready = (g.get_state)(pipeline, std::ptr::null_mut(), std::ptr::null_mut(), 5 * SECOND) != STATE_CHANGE_FAILURE;
                    if ready {
                        let mut sample = (g.pull_preroll)(sink, 5 * SECOND);
                        // A frame further in, when there is one.
                        if (g.seek_simple)(pipeline, FORMAT_TIME, SEEK_FLUSH_KEY_UNIT, (SECOND / 2) as i64) != 0
                            && (g.get_state)(pipeline, std::ptr::null_mut(), std::ptr::null_mut(), 5 * SECOND) != STATE_CHANGE_FAILURE
                        {
                            let later = (g.pull_preroll)(sink, 5 * SECOND);
                            if !later.is_null() {
                                if !sample.is_null() {
                                    (g.mini_object_unref)(sample);
                                }
                                sample = later;
                            }
                        }
                        if !sample.is_null() {
                            out = picture(g, sample);
                            (g.mini_object_unref)(sample);
                        }
                    }
                }
                (g.set_state)(pipeline, STATE_NULL);
                if !sink.is_null() {
                    (g.object_unref)(sink);
                }
                (g.object_unref)(pipeline);
                out
            }
        }

        unsafe fn picture(g: &Gst, sample: P) -> Option<Picture> {
            let caps = (g.sample_get_caps)(sample);
            let buffer = (g.sample_get_buffer)(sample);
            if caps.is_null() || buffer.is_null() {
                return None;
            }
            let s = (g.caps_get_structure)(caps, 0);
            let (mut w, mut h) = (0, 0);
            if s.is_null() || (g.structure_get_int)(s, c"width".as_ptr(), &mut w) == 0 || (g.structure_get_int)(s, c"height".as_ptr(), &mut h) == 0 || w <= 0 || h <= 0 {
                return None;
            }
            let mut map: MapInfo = std::mem::zeroed();
            if (g.buffer_map)(buffer, &mut map, MAP_READ) == 0 {
                return None;
            }
            let (w, h) = (w as u32, h as u32);
            // RGBA rows are padded to 4 bytes, which RGBA always is: the rows are w * 4 long.
            let need = (w * h * 4) as usize;
            let frame = if map.size >= need { Some(std::slice::from_raw_parts(map.data, need).to_vec()) } else { None };
            (g.buffer_unmap)(buffer, &mut map);
            let full = image::RgbaImage::from_raw(w, h, frame?)?;
            let (tw, th) = fit(w, h);
            let small = if (tw, th) == (w, h) { full } else { image::imageops::thumbnail(&full, tw, th) };
            Some(Picture { width: small.width(), height: small.height(), rgba: small.into_raw(), premultiplied: false })
        }
    }

    /// The file's address as GLib writes it (`file:///home/a/My%20Photo.jpg`), which names its cached picture.
    pub(super) fn uri(path: &Path) -> String {
        let mut out = String::from("file://");
        for &b in path.as_os_str().as_encoded_bytes() {
            if b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
        out
    }

    /// The picture GNOME made of `path`, in `home`'s thumbnail cache, if it is newer than the file.
    pub(super) fn cached(home: &Path, path: &Path) -> Option<Picture> {
        let path = path.canonicalize().ok()?;
        let changed = std::fs::metadata(&path).ok()?.modified().ok()?;
        let name = format!("{:x}.png", Md5::digest(uri(&path).as_bytes()));
        for size in ["x-large", "large", "normal"] {
            let p = home.join(".cache/thumbnails").join(size).join(&name);
            let Ok(meta) = std::fs::metadata(&p) else { continue };
            if meta.modified().ok()? < changed {
                continue;
            }
            if let Some(pic) = std::fs::read(&p).ok().and_then(|b| decode(&b)) {
                debug_assert!(fit(pic.width, pic.height) == (pic.width, pic.height));
                return Some(pic);
            }
        }
        None
    }
}

#[cfg(windows)]
mod system {
    //! The shell's own thumbnail (what File Explorer shows: photos, HEIC with its extension, video frames); the
    //! `image` crate for bytes.
    use super::{decode, fit, Picture, SIDE};
    use crate::asset::Kind;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ};
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

    pub fn file(path: &Path, kind: Kind) -> Option<Picture> {
        // Never read whole when it is kept online only: that would download it.
        shell(path).or_else(|| if kind == Kind::Photo && !crate::media_date::online_only(path) { std::fs::read(path).ok().and_then(|b| decode(&b)) } else { None })
    }

    pub(super) fn shell(path: &Path) -> Option<Picture> {
        // The shell takes only backslashes.
        let path = std::path::PathBuf::from(path.to_string_lossy().replace('/', "\\"));
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        unsafe {
            // Once per thread; a second call answers "already" and is harmless.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let bitmap = factory.GetImage(SIZE { cx: SIDE as i32, cy: SIDE as i32 }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY).ok()?;
            let mut info = BITMAP::default();
            let got = GetObjectW(HGDIOBJ(bitmap.0), std::mem::size_of::<BITMAP>() as i32, Some((&mut info as *mut BITMAP).cast()));
            let (w, h) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
            let mut out = None;
            if got != 0 && w > 0 && h > 0 {
                let mut header = BITMAPINFO::default();
                header.bmiHeader = BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                };
                let mut bgra = vec![0u8; (w * h * 4) as usize];
                let dc = GetDC(None);
                let lines = GetDIBits(dc, bitmap, 0, h, Some(bgra.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
                ReleaseDC(None, dc);
                if lines == h as i32 {
                    // BGRA to RGBA; a picture with no alpha at all comes back with alpha 0: make it opaque.
                    let opaque = bgra.chunks_exact(4).all(|p| p[3] == 0);
                    for p in bgra.chunks_exact_mut(4) {
                        p.swap(0, 2);
                        if opaque {
                            p[3] = 255;
                        }
                    }
                    out = Some(Picture { width: w, height: h, rgba: bgra, premultiplied: true });
                }
            }
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            // "Bigger size OK" can hand back more than was asked: make it small.
            out.and_then(|p| {
                let (w, h) = fit(p.width, p.height);
                if (w, h) == (p.width, p.height) {
                    return Some(p);
                }
                let full = image::RgbaImage::from_raw(p.width, p.height, p.rgba)?;
                let small = image::imageops::thumbnail(&full, w, h);
                Some(Picture { width: w, height: h, rgba: small.into_raw(), premultiplied: true })
            })
        }
    }

    pub fn bytes(bytes: &[u8]) -> Option<Picture> {
        decode(bytes)
    }

    pub fn photos(_: &str) -> Option<Picture> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use std::path::{Path, PathBuf};

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
    }

    fn asset(origin: Origin, name: &str, kind: Kind) -> Asset {
        Asset {
            origin,
            filename: name.into(),
            relative: name.into(),
            kind,
            size: 0,
            modified: Utc::now(),
            taken: None,
            location: None,
            description: None,
            favorite: false,
            albums: vec![],
            sidecar: None,
            live_video: None,
            is_live_video: false,
            inside_date: None,
            duration_ms: None,
            archived: false,
        }
    }

    #[test]
    fn fit_keeps_the_shape_and_never_enlarges() {
        assert_eq!(fit(64, 48), (64, 48));
        assert_eq!(fit(4000, 3000), (320, 240));
        assert_eq!(fit(3000, 4000), (240, 320));
        assert_eq!(fit(10000, 10), (320, 1));
    }

    #[test]
    fn a_photo_file_gives_its_picture() {
        let p = picture(&asset(Origin::File(fixture("sample.jpg")), "sample.jpg", Kind::Photo), None).expect("a picture");
        assert_eq!((p.width, p.height), (64, 48));
        assert_eq!(p.rgba.len(), 64 * 48 * 4);
        assert!(p.rgba.chunks_exact(4).all(|px| px[3] == 255), "a JPEG is opaque");
    }

    #[test]
    fn a_photo_in_a_zip_gives_its_picture_and_a_tgz_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("takeout-1.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        z.start_file("Takeout/Google Photos/IMG_1.jpg", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut z, &std::fs::read(fixture("sample.jpg")).unwrap()).unwrap();
        z.finish().unwrap();
        let entry = "Takeout/Google Photos/IMG_1.jpg".to_string();
        let p = picture(&asset(Origin::Archive(zip_path, entry.clone()), "IMG_1.jpg", Kind::Photo), None).expect("a picture");
        assert_eq!((p.width, p.height), (64, 48));
        assert_eq!(picture(&asset(Origin::Archive(dir.path().join("takeout-1.tgz"), entry), "IMG_1.jpg", Kind::Photo), None), None);
    }

    /// A phone video: a sound track beside the picture, and turned a quarter (640×360 stored, shown upright). On
    /// Linux the frame comes from GStreamer, part of GNOME and of the Flatpak runtime.
    #[test]
    fn a_phone_video_with_sound_gives_an_upright_frame() {
        let p = picture(&asset(Origin::File(fixture("portrait-sound.mp4")), "portrait-sound.mp4", Kind::Video), None).expect("a frame");
        assert!(p.height > p.width, "upright: {}×{}", p.width, p.height);
        assert!(p.height <= SIDE);
    }

    #[test]
    fn a_damaged_file_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("broken.jpg");
        std::fs::write(&f, b"not a picture at all").unwrap();
        assert_eq!(picture(&asset(Origin::File(f), "broken.jpg", Kind::Photo), None), None);
    }

    /// The Mac draws a video's frame itself; Linux and Windows only when the system has one (not in a test folder).
    #[cfg(target_os = "macos")]
    #[test]
    fn a_video_file_gives_a_frame() {
        let p = picture(&asset(Origin::File(fixture("sample.mp4")), "sample.mp4", Kind::Video), None).expect("a frame");
        assert!(p.width > 0 && p.height > 0 && p.width <= SIDE && p.height <= SIDE);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_online_only_file_gives_no_picture() {
        for (name, kind) in [("sample.jpg", Kind::Photo), ("sample.mp4", Kind::Video)] {
            let a = asset(Origin::File(fixture(name)), name, kind);
            assert!(picture(&a, None).is_some(), "{name} has a picture");
            crate::media_date::tests::STUBBED.set(Some(fixture(name)));
            assert!(picture(&a, None).is_none(), "{name} online only: drawing it would download it");
        }
    }

    /// Windows draws both itself (the shell's thumbnails), the video with Media Foundation.
    #[cfg(windows)]
    #[test]
    fn the_shell_gives_a_photo_and_a_video_frame() {
        let p = system::shell(&fixture("sample.jpg")).expect("the shell's picture");
        assert!(p.width > 0 && p.width <= SIDE && p.height <= SIDE);
        let v = system::shell(&fixture("sample.mp4")).expect("the shell's frame");
        assert!(v.width > 0 && v.width <= SIDE && v.height <= SIDE);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_cache_name_follows_glib() {
        assert_eq!(system::uri(Path::new("/home/a/My Photo#1.jpg")), "file:///home/a/My%20Photo%231.jpg");
        // Checked against GNOME's own cache on the Linux machine: "Stories • Instagram.mp4".
        assert_eq!(system::uri(Path::new("/d/Stories \u{2022} Instagram.mp4")), "file:///d/Stories%20%E2%80%A2%20Instagram.mp4");
    }

    /// GStreamer is part of GNOME (and of the Flatpak runtime): a video gives its frame even before Files has
    /// made one.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_video_file_gives_a_frame() {
        let p = picture(&asset(Origin::File(fixture("sample.mp4")), "sample.mp4", Kind::Video), None).expect("a frame");
        assert!(p.width > 0 && p.height > 0 && p.width <= SIDE && p.height <= SIDE);
        assert!(p.rgba.chunks_exact(4).any(|px| px[0] > 200 && px[1] < 60), "the colour bars, not a blank frame");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_video_gets_the_picture_gnome_made_and_none_without_one() {
        use md5::{Digest, Md5};
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let video = dir.path().join("My Clip.mp4");
        std::fs::write(&video, b"a video").unwrap();
        assert_eq!(system::cached(&home, &video), None);
        let name = format!("{:x}.png", Md5::digest(system::uri(&video.canonicalize().unwrap()).as_bytes()));
        let large = home.join(".cache/thumbnails/large");
        std::fs::create_dir_all(&large).unwrap();
        image::RgbImage::from_pixel(256, 144, image::Rgb([200, 30, 30])).save(large.join(name)).unwrap();
        let p = system::cached(&home, &video).expect("GNOME's picture");
        assert_eq!((p.width, p.height), (256, 144));
    }
}
