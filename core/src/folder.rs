//! A folder as a source (its photos and videos, subfolders included, hidden ones left out) and as a destination
//! (each file with an `.xmp` sidecar, a subfolder per album, the capture date as modified time).

use crate::asset::{self, Asset, Kind, Origin};
use crate::immich::MediaTypes;
use crate::state::{sha1_file, State};
use crate::transfer::{Destination, Item, Sent, Source, Status};
use crate::xmp;
use chrono::{DateTime, Utc};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

pub struct FolderSource {
    pub root: PathBuf,
    /// The extensions to keep (the server's list when the destination is Immich).
    pub types: MediaTypes,
}

impl FolderSource {
    pub fn new(root: &Path, types: Option<MediaTypes>) -> FolderSource {
        let types = types.unwrap_or_else(|| MediaTypes {
            image: asset::PHOTO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            video: asset::VIDEO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
        });
        FolderSource { root: root.to_path_buf(), types }
    }
}

fn sidecar_for(file: &Path) -> Option<PathBuf> {
    let name = file.file_name()?.to_string_lossy().to_string();
    let dir = file.parent()?;
    for candidate in [format!("{name}.xmp"), format!("{name}.XMP"), format!("{}.xmp", asset::stem(&name)), format!("{}.XMP", asset::stem(&name))] {
        let p = dir.join(candidate);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

impl Source for FolderSource {
    fn describe(&self) -> String {
        format!("the folder {}", self.root.display())
    }

    fn list(&self) -> Result<Vec<Asset>, String> {
        if !self.root.is_dir() {
            return Err(format!("The folder {} isn't there.", self.root.display()));
        }
        let mut out: Vec<Asset> = Vec::new();
        let walker = walkdir::WalkDir::new(&self.root)
            .follow_links(false)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for entry in walker {
            let entry = entry.map_err(|e| format!("Can't read part of the folder: {e}"))?;
            if !entry.file_type().is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(kind) = self.types.kind(&asset::extension(&name)) else { continue };
            let meta = entry.metadata().map_err(|e| e.to_string())?;
            let modified: DateTime<Utc> = meta.modified().map(DateTime::from).unwrap_or_else(|_| Utc::now());
            let path = entry.path().to_path_buf();
            let relative = path.strip_prefix(&self.root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let sidecar = sidecar_for(&path);
            let mut a = Asset {
                origin: Origin::File(path),
                filename: name,
                relative,
                kind,
                size: meta.len(),
                modified,
                taken: None,
                location: None,
                description: None,
                favorite: false,
                albums: Vec::new(),
                sidecar: sidecar.clone(),
                live_video: None,
                is_live_video: false,
                duration_ms: None,
                archived: false,
            };
            if let Some(s) = sidecar.and_then(|s| std::fs::read_to_string(s).ok()) {
                xmp::read_into(&s, &mut a);
            }
            out.push(a);
        }
        pair_live_photos(&mut out);
        Ok(out)
    }

    fn sha1(&self, asset: &Asset, state: &Mutex<State>) -> Option<String> {
        match &asset.origin {
            Origin::File(p) => state.lock().unwrap().sha1(p).ok(),
            _ => None,
        }
    }

    fn fetch(&self, asset: &Asset, _scratch: &Path, _progress: &Arc<AtomicU64>) -> Result<PathBuf, String> {
        match &asset.origin {
            Origin::File(p) => Ok(p.clone()),
            _ => Err("Not a file.".into()),
        }
    }
}

/// A HEIC/JPG and a MOV with the same name in the same folder are one Live Photo.
pub fn pair_live_photos(assets: &mut [Asset]) {
    let mut videos: HashMap<(String, String), usize> = HashMap::new();
    for (i, a) in assets.iter().enumerate() {
        if a.kind == Kind::Video && asset::extension(&a.filename) == ".mov" {
            let dir = a.relative.rsplit_once('/').map(|(d, _)| d).unwrap_or("").to_string();
            videos.insert((dir, asset::stem(&a.filename).to_lowercase()), i);
        }
    }
    let mut pairs = Vec::new();
    for (i, a) in assets.iter().enumerate() {
        let ext = asset::extension(&a.filename);
        if a.kind == Kind::Photo && matches!(ext.as_str(), ".heic" | ".heif" | ".jpg" | ".jpeg") {
            let dir = a.relative.rsplit_once('/').map(|(d, _)| d).unwrap_or("").to_string();
            if let Some(&v) = videos.get(&(dir, asset::stem(&a.filename).to_lowercase())) {
                pairs.push((i, v));
            }
        }
    }
    for (still, video) in pairs {
        assets[still].live_video = Some(video);
        assets[video].is_live_video = true;
    }
}

pub struct FolderDestination {
    pub root: PathBuf,
}

/// A name for the file that is free in `dir`: `IMG.jpg`, then `IMG (1).jpg`, …
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let (stem, ext) = (asset::stem(name), &name[asset::stem(name).len()..]);
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

/// Folder names can't hold `/` and a few other characters on every system.
fn safe(name: &str) -> String {
    let s: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "_".into() } else { s }
}

impl FolderDestination {
    /// Where an asset goes: its first album's subfolder, or the source's own subfolders for folder sources.
    fn dir_for(&self, a: &Asset) -> PathBuf {
        if let Some(album) = a.albums.first() {
            return self.root.join(safe(album));
        }
        match a.relative.rsplit_once('/') {
            Some((dir, _)) if matches!(a.origin, Origin::File(_) | Origin::Archive(..)) => dir.split('/').fold(self.root.clone(), |p, d| p.join(safe(d))),
            _ => self.root.clone(),
        }
    }
}

impl Destination for FolderDestination {
    fn describe(&self) -> String {
        format!("the folder {}", self.root.display())
    }

    fn key(&self) -> String {
        format!("folder:{}", self.root.display())
    }

    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        for it in items.iter_mut() {
            let target = self.dir_for(&it.asset).join(&it.asset.filename);
            let Ok(meta) = std::fs::metadata(&target) else { continue };
            if meta.len() != it.asset.size && it.asset.size != 0 {
                continue;
            }
            let same = match &it.sha1 {
                Some(s) => sha1_file(&target).ok().as_deref() == Some(s.as_str()),
                None => it.asset.size != 0,
            };
            if same {
                it.status = Status::AlreadyThere;
                it.sent_as = Some(target.to_string_lossy().into());
            }
        }
        Ok(())
    }

    fn put(&self, a: &Asset, file: &Path, _live: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        let dir = self.dir_for(a);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't make {}: {e}", dir.display()))?;
        let target = free_name(&dir, &a.filename);
        let part = target.with_file_name(format!(".{}.part", target.file_name().unwrap().to_string_lossy()));
        let copied = std::fs::copy(file, &part).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            if e.raw_os_error() == Some(28) { "Failed: disk full".to_string() } else { format!("Can't write {}: {e}", target.display()) }
        })?;
        progress.fetch_add(copied, Ordering::Relaxed);
        std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
        let sidecar = target.with_file_name(format!("{}.xmp", target.file_name().unwrap().to_string_lossy()));
        match &a.sidecar {
            Some(s) => {
                std::fs::copy(s, &sidecar).map_err(|e| e.to_string())?;
            }
            None if a.has_extra_metadata() => std::fs::write(&sidecar, xmp::write(a)).map_err(|e| e.to_string())?,
            None => {}
        }
        // The capture date when known, else the source's own time for the file (a copy would otherwise get today's).
        if let Ok(f) = std::fs::File::options().write(true).open(&target) {
            let _ = f.set_modified(std::time::SystemTime::from(a.created()));
        }
        Ok(Sent::new(target.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_media_with_sidecars_pairs_live_photos_and_skips_hidden() {
        let d = tempfile::tempdir().unwrap();
        let r = d.path();
        std::fs::create_dir_all(r.join("2019")).unwrap();
        std::fs::create_dir_all(r.join(".hidden")).unwrap();
        for f in ["2019/IMG_1.HEIC", "2019/IMG_1.MOV", "2019/IMG_2.jpg", "notes.txt", ".hidden/x.jpg", ".y.jpg"] {
            std::fs::write(r.join(f), b"x").unwrap();
        }
        std::fs::write(r.join("2019/IMG_2.jpg.xmp"), "<x xmp:Rating=\"5\"/>").unwrap();
        let list = FolderSource::new(r, None).list().unwrap();
        let names: Vec<&str> = list.iter().map(|a| a.relative.as_str()).collect();
        assert_eq!(names, ["2019/IMG_1.HEIC", "2019/IMG_1.MOV", "2019/IMG_2.jpg"]);
        assert_eq!(list[0].live_video, Some(1));
        assert!(list[1].is_live_video);
        assert!(list[2].favorite, "sidecar read");
        assert!(list[2].sidecar.is_some());
    }

    #[test]
    fn a_folder_receives_files_by_album_with_sidecars_and_dates_and_never_overwrites() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("src.jpg");
        std::fs::write(&src, b"photo").unwrap();
        let dest = FolderDestination { root: d.path().join("out") };
        let mut a = FolderSource::new(d.path(), None).list().unwrap().remove(0);
        a.origin = Origin::Immich("id".into());
        a.albums = vec!["Beach: 2019".into()];
        a.taken = Some(DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().with_timezone(&Utc));
        let p = Arc::new(AtomicU64::new(0));
        let first = dest.put(&a, &src, None, &p).unwrap().id;
        assert!(Path::new(&first).ends_with("Beach_ 2019/src.jpg"), "{first}");
        assert!(Path::new(&format!("{first}.xmp")).is_file());
        let mtime: DateTime<Utc> = std::fs::metadata(&first).unwrap().modified().unwrap().into();
        assert_eq!(mtime, a.taken.unwrap());
        let second = dest.put(&a, &src, None, &p).unwrap().id;
        assert!(second.ends_with("src (1).jpg"));
        let mut items = vec![Item { asset: a, selected: true, status: Status::Waiting, sha1: None, sent_as: None }];
        dest.check(&mut items).unwrap();
        assert_eq!(items[0].status, Status::AlreadyThere);
    }
}
