//! iCloud Photos on the Mac, through the Photos library and PhotoKit (SPECIFICATION 3.2). Photos.app's own iCloud
//! sync carries the changes to and from iCloud, so the app needs no Apple sign-in. macOS asks once for access.
//!
//! As a source: each asset's original (its edited version when edited, and the original too when asked), with its
//! capture date, place, favourite flag and albums; a Live Photo's video goes first, as Immich wants. When "Optimise
//! Mac Storage" keeps only a preview on the Mac, PhotoKit fetches the original from iCloud.
//! As a destination: each file is imported with its capture date, place, favourite flag and albums; a Live Photo is
//! imported as one pair. Nothing is ever deleted from the library.

use crate::asset::{Asset, Kind, Origin};
use crate::state::State;
use crate::transfer::{Destination, Item, Sent, Source, Status};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// PhotoKit's resource types (`PHAssetResourceType`).
pub mod resource {
    pub const PHOTO: i64 = 1;
    pub const VIDEO: i64 = 2;
    pub const FULL_SIZE_PHOTO: i64 = 5;
    pub const FULL_SIZE_VIDEO: i64 = 6;
    pub const PAIRED_VIDEO: i64 = 9;
    pub const FULL_SIZE_PAIRED_VIDEO: i64 = 10;
}

/// One of an asset's resources: its type and the file name PhotoKit gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Res {
    pub kind: i64,
    pub name: String,
    /// Bytes, when Photos tells (0 when not).
    pub size: u64,
}

/// What to send for one Photos asset: the main file, a Live Photo's video, and the original of an edited photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Picked {
    pub main: Res,
    pub paired: Option<Res>,
    pub original: Option<Res>,
}

/// Picks the files to send: the edited version when there is one (`FullSize…`), else the original; the Live
/// video likewise; and, when `edited_originals`, the untouched original of an edited photo too. The names follow
/// the original's (an edit's own name is often `FullSizeRender.jpeg`).
pub fn pick(resources: &[Res], edited_originals: bool) -> Option<Picked> {
    use resource::*;
    let find = |k: i64| resources.iter().find(|r| r.kind == k).cloned();
    let stem_of = |r: &Res| crate::asset::stem(&r.name).to_string();
    let ext_of = |r: &Res| {
        let e = crate::asset::extension(&r.name);
        if e.is_empty() { String::new() } else { r.name[r.name.len() - e.len()..].to_string() }
    };
    let (original, edited) = match (find(PHOTO), find(FULL_SIZE_PHOTO), find(VIDEO), find(FULL_SIZE_VIDEO)) {
        (Some(o), e, _, _) => (o, e),
        (None, _, Some(o), e) => (o, e),
        _ => return None,
    };
    let base = stem_of(&original);
    let main = match &edited {
        Some(e) => Res { kind: e.kind, name: format!("{base}{}", ext_of(e)), size: e.size },
        None => original.clone(),
    };
    let paired = find(FULL_SIZE_PAIRED_VIDEO).or_else(|| find(PAIRED_VIDEO)).map(|v| {
        let ext = ext_of(&v);
        Res { kind: v.kind, name: format!("{base}{}", if ext.is_empty() { ".MOV".to_string() } else { ext }), size: v.size }
    });
    // The original beside the edit only when its file differs from the edit's name (else two files clash).
    let original = (edited_originals && edited.is_some()).then(|| {
        let name = if original.name.eq_ignore_ascii_case(&main.name) { format!("{base} (original){}", ext_of(&original)) } else { original.name.clone() };
        Res { kind: original.kind, name, size: original.size }
    });
    Some(Picked { main, paired, original })
}

/// A Photos asset as PhotoKit describes it, before it becomes shared asset records.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub video: bool,
    pub taken: Option<chrono::DateTime<chrono::Utc>>,
    pub location: Option<crate::asset::Location>,
    pub favorite: bool,
    pub duration_ms: Option<u64>,
    pub albums: Vec<String>,
    pub resources: Vec<Res>,
}

/// Turns found assets into the shared records: one per file to send, the Live video right after its still.
pub fn records(found: &[Found], edited_originals: bool) -> Vec<Asset> {
    let mut out = Vec::new();
    for f in found {
        let Some(p) = pick(&f.resources, edited_originals) else { continue };
        let modified = f.taken.unwrap_or_else(chrono::Utc::now);
        let make = |r: &Res, kind: Kind| Asset {
            origin: Origin::Photos(f.id.clone(), r.kind),
            filename: r.name.clone(),
            relative: r.name.clone(),
            kind,
            size: r.size,
            modified,
            taken: f.taken,
            location: f.location,
            description: None,
            favorite: f.favorite,
            albums: f.albums.clone(),
            sidecar: None,
            live_video: None,
            is_live_video: false,
            inside_date: None,
            duration_ms: if kind == Kind::Video { f.duration_ms } else { None },
            archived: false,
        };
        let still = out.len();
        out.push(make(&p.main, if f.video { Kind::Video } else { Kind::Photo }));
        if let Some(v) = &p.paired {
            let mut video = make(v, Kind::Video);
            video.is_live_video = true;
            video.duration_ms = None;
            out.push(video);
            out[still].live_video = Some(still + 1);
        }
        if let Some(o) = &p.original {
            out.push(make(o, Kind::Photo));
        }
    }
    out
}

#[cfg(target_os = "macos")]
mod kit {
    //! The calls into PhotoKit. Every call runs inside an autorelease pool; completion handlers report back
    //! through channels, so the transfer threads simply wait.
    use super::{Found, Res};
    use crate::asset::Location;
    use block2::RcBlock;
    use chrono::{DateTime, TimeZone, Utc};
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::AnyThread;
    use objc2::runtime::ProtocolObject;
    use objc2_core_location::CLLocation;
    use objc2_foundation::{NSArray, NSDate, NSError, NSString, NSURL};
    use objc2_photos::*;
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::mpsc::channel;

    pub const NO_ACCESS: &str = "Gallery Syncher has no access to Photos. Allow it in System Settings → Privacy & Security → Photos.";

    /// Asks macOS for access to the Photos library the first time; afterwards answers at once.
    pub fn authorize() -> Result<(), String> {
        let status = unsafe { PHPhotoLibrary::authorizationStatusForAccessLevel(PHAccessLevel::ReadWrite) };
        let status = if status == PHAuthorizationStatus::NotDetermined {
            let (tx, rx) = channel();
            let handler = RcBlock::new(move |s: PHAuthorizationStatus| {
                let _ = tx.send(s);
            });
            unsafe { PHPhotoLibrary::requestAuthorizationForAccessLevel_handler(PHAccessLevel::ReadWrite, &handler) };
            rx.recv().map_err(|_| NO_ACCESS.to_string())?
        } else {
            status
        };
        if status == PHAuthorizationStatus::Authorized {
            Ok(())
        } else if status == PHAuthorizationStatus::Limited {
            Err("Gallery Syncher can see only some of your photos. Allow full access in System Settings → Privacy & Security → Photos.".into())
        } else {
            Err(NO_ACCESS.into())
        }
    }

    fn date(d: Option<Retained<NSDate>>) -> Option<DateTime<Utc>> {
        let secs = d?.timeIntervalSince1970();
        Utc.timestamp_millis_opt((secs * 1000.0) as i64).single()
    }

    /// Album titles by asset id, from the user's own albums.
    fn album_names() -> HashMap<String, Vec<String>> {
        let mut out: HashMap<String, Vec<String>> = HashMap::new();
        autoreleasepool(|_| unsafe {
            let albums = PHAssetCollection::fetchAssetCollectionsWithType_subtype_options(PHAssetCollectionType::Album, PHAssetCollectionSubtype::Any, None);
            for i in 0..albums.count() {
                let album = albums.objectAtIndex(i);
                let Some(title) = album.localizedTitle() else { continue };
                let title = title.to_string();
                let assets = PHAsset::fetchAssetsInAssetCollection_options(&album, None);
                for j in 0..assets.count() {
                    out.entry(assets.objectAtIndex(j).localIdentifier().to_string()).or_default().push(title.clone());
                }
            }
        });
        out
    }

    /// Every photo and video in the library (hidden ones left out, as Photos shows them).
    pub fn list() -> Result<Vec<Found>, String> {
        authorize()?;
        let albums = album_names();
        let mut out = Vec::new();
        autoreleasepool(|_| unsafe {
            let all = PHAsset::fetchAssetsWithOptions(None);
            for i in 0..all.count() {
                let a = all.objectAtIndex(i);
                let id = a.localIdentifier().to_string();
                let video = a.mediaType() == PHAssetMediaType::Video;
                let location = a.location().map(|l| {
                    let c = l.coordinate();
                    Location { latitude: c.latitude, longitude: c.longitude }
                });
                let resources = PHAssetResource::assetResourcesForAsset(&a);
                let resources = (0..resources.count())
                    .map(|k| {
                        let r = resources.objectAtIndex(k);
                        Res { kind: r.r#type().0 as i64, name: r.originalFilename().to_string(), size: file_size(&r) }
                    })
                    .collect();
                out.push(Found {
                    albums: albums.get(&id).cloned().unwrap_or_default(),
                    id,
                    video,
                    taken: date(a.creationDate()),
                    location,
                    favorite: a.isFavorite(),
                    duration_ms: video.then(|| (a.duration() * 1000.0) as u64),
                    resources,
                });
            }
        });
        Ok(out)
    }

    /// A resource's size: PhotoKit has no method for it, but keeps it under the key `fileSize`.
    fn file_size(r: &PHAssetResource) -> u64 {
        let key = NSString::from_str("fileSize");
        let value: Option<Retained<objc2_foundation::NSNumber>> = unsafe { objc2::msg_send![r, valueForKey: &*key] };
        value.map(|n| n.unsignedLongLongValue()).unwrap_or(0)
    }

    fn asset_by_id(id: &str) -> Option<Retained<PHAsset>> {
        unsafe {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
            let found = PHAsset::fetchAssetsWithLocalIdentifiers_options(&ids, None);
            (found.count() > 0).then(|| found.objectAtIndex(0))
        }
    }

    /// True when an asset with this id is still in the library.
    pub fn exists(id: &str) -> bool {
        autoreleasepool(|_| asset_by_id(id).is_some())
    }

    /// Writes one resource of an asset to `to`, fetching it from iCloud when needed.
    pub fn export(id: &str, kind: i64, to: &Path, progress: impl Fn(f64) + Send + Sync + 'static) -> Result<(), String> {
        let rx = autoreleasepool(|_| -> Result<_, String> {
            let asset = asset_by_id(id).ok_or("That photo is no longer in the Photos library.")?;
            let resources = unsafe { PHAssetResource::assetResourcesForAsset(&asset) };
            let resource = (0..resources.count())
                .map(|k| resources.objectAtIndex(k))
                .find(|r| unsafe { r.r#type() }.0 as i64 == kind)
                .ok_or("That photo's file is missing in Photos.")?;
            let options = unsafe { PHAssetResourceRequestOptions::new() };
            unsafe { options.setNetworkAccessAllowed(true) };
            let handler = RcBlock::new(move |p: f64| progress(p));
            unsafe { options.setProgressHandler(RcBlock::as_ptr(&handler) as _) };
            let url = NSURL::fileURLWithPath(&NSString::from_str(&to.to_string_lossy()));
            let (tx, rx) = channel();
            let done = RcBlock::new(move |err: *mut NSError| {
                let msg = unsafe { err.as_ref() }.map(|e| e.localizedDescription().to_string());
                let _ = tx.send(msg);
            });
            unsafe { PHAssetResourceManager::defaultManager().writeDataForAssetResource_toFile_options_completionHandler(&resource, &url, Some(&options), &done) };
            Ok(rx)
        })?;
        match rx.recv() {
            Ok(None) => Ok(()),
            Ok(Some(e)) => Err(format!("Photos couldn't hand over the file: {e}")),
            Err(_) => Err("Photos stopped before handing over the file.".into()),
        }
    }

    /// What to set on an imported asset.
    pub struct Import<'a> {
        pub file: &'a Path,
        pub video: bool,
        pub paired_video: Option<&'a Path>,
        pub filename: &'a str,
        pub taken: Option<DateTime<Utc>>,
        pub location: Option<Location>,
        pub favorite: bool,
    }

    /// Imports one file (and its Live video) as a new asset. Returns its id.
    pub fn import(i: &Import) -> Result<String, String> {
        authorize()?;
        autoreleasepool(|_| {
            let id = std::cell::RefCell::new(None::<String>);
            let block = RcBlock::new(|| unsafe {
                let request = PHAssetCreationRequest::creationRequestForAsset();
                let options = PHAssetResourceCreationOptions::new();
                options.setOriginalFilename(Some(&NSString::from_str(i.filename)));
                let url = NSURL::fileURLWithPath(&NSString::from_str(&i.file.to_string_lossy()));
                let kind = if i.video { PHAssetResourceType::Video } else { PHAssetResourceType::Photo };
                request.addResourceWithType_fileURL_options(kind, &url, Some(&options));
                if let Some(v) = i.paired_video {
                    let vurl = NSURL::fileURLWithPath(&NSString::from_str(&v.to_string_lossy()));
                    request.addResourceWithType_fileURL_options(PHAssetResourceType::PairedVideo, &vurl, None);
                }
                if let Some(t) = i.taken {
                    request.setCreationDate(Some(&NSDate::dateWithTimeIntervalSince1970(t.timestamp_millis() as f64 / 1000.0)));
                }
                if let Some(l) = i.location {
                    let loc = CLLocation::initWithLatitude_longitude(CLLocation::alloc(), l.latitude, l.longitude);
                    request.setLocation(Some(&loc));
                }
                request.setFavorite(i.favorite);
                *id.borrow_mut() = request.placeholderForCreatedAsset().map(|p| p.localIdentifier().to_string());
            });
            unsafe { PHPhotoLibrary::sharedPhotoLibrary().performChangesAndWait_error(RcBlock::as_ptr(&block) as _) }
                .map_err(|e| format!("Photos refused the file: {}", e.localizedDescription()))?;
            drop(block);
            id.into_inner().ok_or_else(|| "Photos made no asset for the file.".to_string())
        })
    }

    /// Puts assets into albums by title, making the missing albums.
    pub fn add_to_albums(wanted: &HashMap<String, Vec<String>>) -> Result<(), String> {
        autoreleasepool(|_| {
            let mut existing: HashMap<String, Retained<PHAssetCollection>> = HashMap::new();
            unsafe {
                let albums = PHAssetCollection::fetchAssetCollectionsWithType_subtype_options(PHAssetCollectionType::Album, PHAssetCollectionSubtype::AlbumRegular, None);
                for i in 0..albums.count() {
                    let a = albums.objectAtIndex(i);
                    if let Some(t) = a.localizedTitle() {
                        existing.entry(t.to_string()).or_insert(a);
                    }
                }
            }
            for (title, ids) in wanted {
                let assets: Vec<Retained<PHAsset>> = ids.iter().filter_map(|id| asset_by_id(id)).collect();
                if assets.is_empty() {
                    continue;
                }
                let assets = NSArray::from_retained_slice(&assets);
                let album = existing.get(title).cloned();
                let block = RcBlock::new(|| unsafe {
                    let request = match &album {
                        Some(a) => PHAssetCollectionChangeRequest::changeRequestForAssetCollection(a),
                        None => Some(PHAssetCollectionChangeRequest::creationRequestForAssetCollectionWithTitle(&NSString::from_str(title))),
                    };
                    if let Some(r) = request {
                        r.addAssets(ProtocolObject::from_ref(&*assets));
                    }
                });
                unsafe { PHPhotoLibrary::sharedPhotoLibrary().performChangesAndWait_error(RcBlock::as_ptr(&block) as _) }
                    .map_err(|e| format!("Photos refused the album \"{title}\": {}", e.localizedDescription()))?;
            }
            Ok(())
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod kit {
    //! The Photos library is the Mac's; elsewhere iCloud Photos comes from Apple's data export (spec 3.3).
    use super::Found;
    use std::collections::HashMap;
    use std::path::Path;
    const MAC_ONLY: &str = "The Photos library is on the Mac only.";
    pub fn list() -> Result<Vec<Found>, String> {
        Err(MAC_ONLY.into())
    }
    pub fn exists(_: &str) -> bool {
        false
    }
    pub fn export(_: &str, _: i64, _: &Path, _: impl Fn(f64) + Send + Sync + 'static) -> Result<(), String> {
        Err(MAC_ONLY.into())
    }
    pub struct Import<'a> {
        pub file: &'a Path,
        pub video: bool,
        pub paired_video: Option<&'a Path>,
        pub filename: &'a str,
        pub taken: Option<chrono::DateTime<chrono::Utc>>,
        pub location: Option<crate::asset::Location>,
        pub favorite: bool,
    }
    pub fn import(_: &Import) -> Result<String, String> {
        Err(MAC_ONLY.into())
    }
    pub fn add_to_albums(_: &HashMap<String, Vec<String>>) -> Result<(), String> {
        Err(MAC_ONLY.into())
    }
}

pub use kit::{exists, list};

/// The Photos library as a source.
pub struct PhotosSource {
    /// Also send the original of each edited photo, beside the edited one (off by default; spec 3.2).
    pub edited_originals: bool,
}

impl Source for PhotosSource {
    fn describe(&self) -> String {
        "the Photos library".into()
    }

    fn list(&self) -> Result<Vec<Asset>, String> {
        Ok(records(&kit::list()?, self.edited_originals))
    }

    /// Photos doesn't tell a file's checksum without handing the file over, so the destination's own duplicate
    /// check (Immich answers "duplicate") does the work.
    fn sha1(&self, _asset: &Asset, _state: &Mutex<State>) -> Option<String> {
        None
    }

    fn fetch(&self, asset: &Asset, scratch: &Path, progress: &Arc<AtomicU64>) -> Result<PathBuf, String> {
        let Origin::Photos(id, kind) = &asset.origin else { return Err("Not a Photos asset.".into()) };
        std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
        let to = scratch.join(crate::asset::leaf_name(&asset.filename));
        let _ = std::fs::remove_file(&to); // PhotoKit won't write over a file
        let p = progress.clone();
        // PhotoKit reports a fraction; the bar counts bytes, so a guess of 4 MB per file until the size is known.
        kit::export(id, *kind, &to, move |f| p.store((f * 4_000_000.0) as u64, Ordering::Relaxed))?;
        if let Ok(m) = std::fs::metadata(&to) {
            progress.store(m.len(), Ordering::Relaxed);
        }
        Ok(to)
    }
}

/// The Photos library as a destination.
pub struct PhotosDestination {
    /// Where a Live Photo's video waits for its still (they are imported together).
    pub scratch: PathBuf,
    /// Album title → ids imported into it, for `finish`.
    albums: Mutex<std::collections::HashMap<String, Vec<String>>>,
}

impl PhotosDestination {
    pub fn new(scratch: &Path) -> PhotosDestination {
        PhotosDestination { scratch: scratch.to_path_buf(), albums: Mutex::new(Default::default()) }
    }
}

/// A Live video waiting for its still: `pending:` and where it waits.
const PENDING: &str = "pending:";

impl Destination for PhotosDestination {
    fn describe(&self) -> String {
        "the Photos library".into()
    }

    fn key(&self) -> String {
        "photos:this-mac".into()
    }

    fn drops(&self, assets: &[Asset]) -> Vec<String> {
        if assets.iter().any(|a| a.description.is_some()) {
            vec!["Photos can't receive descriptions from here; everything else is kept.".into()]
        } else {
            Vec::new()
        }
    }

    /// Files sent before (remembered by their checksum) that are still in the library are already there.
    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        for it in items.iter_mut() {
            if let Some(id) = &it.sent_as {
                if !id.starts_with(PENDING) && kit::exists(id) {
                    it.status = Status::AlreadyThere;
                }
            }
        }
        Ok(())
    }

    fn put(&self, asset: &Asset, file: &Path, live_video: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        if asset.is_live_video {
            // Kept until its still arrives: Photos takes a Live Photo's two files in one import.
            std::fs::create_dir_all(&self.scratch).map_err(|e| e.to_string())?;
            let keep = self.scratch.join(format!("{}-{}", std::process::id(), crate::asset::leaf_name(&asset.filename)));
            std::fs::copy(file, &keep).map_err(|e| e.to_string())?;
            return Ok(Sent::new(format!("{PENDING}{}", keep.display())));
        }
        let paired = live_video.and_then(|v| v.strip_prefix(PENDING)).map(PathBuf::from);
        let r = kit::import(&kit::Import {
            file,
            video: asset.kind == Kind::Video,
            paired_video: paired.as_deref(),
            filename: &asset.filename,
            taken: asset.taken.or(Some(asset.modified)),
            location: asset.location,
            favorite: asset.favorite,
        });
        if let Some(p) = &paired {
            let _ = std::fs::remove_file(p);
        }
        let id = r?;
        progress.fetch_add(std::fs::metadata(file).map(|m| m.len()).unwrap_or(0), Ordering::Relaxed);
        let mut albums = self.albums.lock().unwrap();
        for a in &asset.albums {
            albums.entry(a.clone()).or_default().push(id.clone());
        }
        Ok(Sent::new(id))
    }

    fn finish(&self, items: &[Item]) -> Result<(), String> {
        // Files already there join their albums too.
        let mut wanted = self.albums.lock().unwrap().clone();
        for it in items {
            if let (Status::AlreadyThere, Some(id)) = (&it.status, &it.sent_as) {
                for a in &it.asset.albums {
                    wanted.entry(a.clone()).or_default().push(id.clone());
                }
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        kit::add_to_albums(&wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::resource::*;
    use super::*;

    fn r(kind: i64, name: &str) -> Res {
        Res { kind, name: name.into(), size: 0 }
    }

    #[test]
    fn the_original_goes_unless_the_photo_was_edited() {
        let p = pick(&[r(PHOTO, "IMG_1.HEIC")], false).unwrap();
        assert_eq!(p.main, r(PHOTO, "IMG_1.HEIC"));
        assert_eq!((p.paired, p.original), (None, None));
        // Edited: the edit, under the original's name, and the original too only when asked.
        let edited = [r(PHOTO, "IMG_2.HEIC"), r(FULL_SIZE_PHOTO, "FullSizeRender.jpeg")];
        let p = pick(&edited, false).unwrap();
        assert_eq!(p.main, r(FULL_SIZE_PHOTO, "IMG_2.jpeg"));
        assert_eq!(p.original, None);
        assert_eq!(pick(&edited, true).unwrap().original, Some(r(PHOTO, "IMG_2.HEIC")));
        // An edit with the original's very name: the original is told apart.
        let same = [r(PHOTO, "IMG_3.JPG"), r(FULL_SIZE_PHOTO, "IMG_3.JPG")];
        assert_eq!(pick(&same, true).unwrap().original, Some(r(PHOTO, "IMG_3 (original).JPG")));
        assert_eq!(pick(&[r(99, "x")], false), None);
    }

    #[test]
    fn live_photos_and_videos_pick_their_own_files() {
        let live = [r(PHOTO, "IMG_4.HEIC"), r(PAIRED_VIDEO, "IMG_4.MOV")];
        assert_eq!(pick(&live, false).unwrap().paired, Some(r(PAIRED_VIDEO, "IMG_4.MOV")));
        let edited_live = [r(PHOTO, "IMG_5.HEIC"), r(FULL_SIZE_PHOTO, "FullSizeRender.heic"), r(PAIRED_VIDEO, "IMG_5.MOV"), r(FULL_SIZE_PAIRED_VIDEO, "FullSizeRender.mov")];
        let p = pick(&edited_live, false).unwrap();
        assert_eq!(p.main, r(FULL_SIZE_PHOTO, "IMG_5.heic"));
        assert_eq!(p.paired, Some(r(FULL_SIZE_PAIRED_VIDEO, "IMG_5.mov")));
        let video = [r(VIDEO, "IMG_6.MOV"), r(FULL_SIZE_VIDEO, "FullSizeRender.mov")];
        assert_eq!(pick(&video, false).unwrap().main, r(FULL_SIZE_VIDEO, "IMG_6.mov"));
    }

    #[test]
    fn found_assets_become_records_with_the_live_video_after_its_still() {
        let when = chrono::DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().into();
        let found = vec![
            Found { id: "A".into(), video: false, taken: Some(when), location: None, favorite: true, duration_ms: None, albums: vec!["Beach".into()], resources: vec![r(PHOTO, "IMG_4.HEIC"), r(PAIRED_VIDEO, "IMG_4.MOV")] },
            Found { id: "B".into(), video: true, taken: None, location: None, favorite: false, duration_ms: Some(3200), albums: vec![], resources: vec![r(VIDEO, "IMG_6.MOV")] },
        ];
        let recs = records(&found, false);
        let names: Vec<&str> = recs.iter().map(|a| a.filename.as_str()).collect();
        assert_eq!(names, ["IMG_4.HEIC", "IMG_4.MOV", "IMG_6.MOV"]);
        assert_eq!(recs[0].live_video, Some(1));
        assert!(recs[1].is_live_video && recs[0].favorite && recs[1].albums == ["Beach"]);
        assert_eq!(recs[0].origin, Origin::Photos("A".into(), PHOTO));
        assert_eq!((recs[2].kind, recs[2].duration_ms), (Kind::Video, Some(3200)));
    }
}
