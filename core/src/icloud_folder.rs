//! iCloud Photos on Windows, through the Photos folder of Apple's iCloud for Windows (SPECIFICATION 3.3). Apple's
//! app keeps that folder in step with iCloud Photos, so the app needs no Apple sign-in.
//!
//! As a source it is a plain folder (`folder::FolderSource`); files kept only in iCloud are downloaded by Windows
//! when read. As a destination each file is put in the folder, which iCloud for Windows uploads; iCloud then keeps
//! only what is inside the file, so the capture date also becomes the file's modified time. Albums, favourites,
//! descriptions and places not in the file need the Mac. Like iCloud Photos on the Mac, the app remembers what it
//! sent (Herbert's choice, 2026-11-28): Apple's folder can hold cloud-only files, and checking each by its checksum
//! would download the whole library.

use crate::asset::{self, Asset};
use crate::transfer::{Destination, Item, Sent, Status};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Where iCloud for Windows keeps iCloud Photos: `Pictures\iCloud Photos\Photos` in the user's folder.
pub fn photos_folder(profile: &Path) -> PathBuf {
    profile.join("Pictures").join("iCloud Photos").join("Photos")
}

/// This user's iCloud for Windows Photos folder, or why it can't be used.
pub fn this_pc() -> Result<PathBuf, String> {
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("The user folder isn't known (USERPROFILE is not set).")?;
    check(&photos_folder(&profile))
}

/// The folder when it is there, or why iCloud Photos can't be used without it.
pub fn check(folder: &Path) -> Result<PathBuf, String> {
    let folder = folder.to_path_buf();
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(format!("iCloud for Windows isn't set up for Photos on this PC: its folder {} isn't there. Install iCloud for Windows from the Microsoft Store and turn on Photos.", folder.display()))
    }
}

pub struct ICloudFolderDestination {
    pub root: PathBuf,
    /// Where a file is written before it appears in Apple's folder whole (so iCloud never uploads half a file).
    pub scratch: PathBuf,
}

/// A name for the file that is free in `dir`: `IMG.jpg`, then `IMG (1).jpg`, …
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let name = &asset::leaf_name(name);
    let p = dir.join(name);
    if !p.exists() {
        return p;
    }
    let stem = asset::stem(name);
    let ext = &name[stem.len()..];
    (1..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

impl Destination for ICloudFolderDestination {
    fn describe(&self) -> String {
        "iCloud Photos (the iCloud for Windows folder)".into()
    }

    fn key(&self) -> String {
        "icloud-folder:this-pc".into()
    }

    fn drops(&self, assets: &[Asset]) -> Vec<String> {
        let mut lost = Vec::new();
        if assets.iter().any(|a| !a.albums.is_empty()) {
            lost.push("albums");
        }
        if assets.iter().any(|a| a.favorite) {
            lost.push("favourites");
        }
        if assets.iter().any(|a| a.description.is_some()) {
            lost.push("descriptions");
        }
        if assets.iter().any(|a| a.location.is_some()) {
            lost.push("places not written inside the file");
        }
        match lost.as_slice() {
            [] => Vec::new(),
            [one] => vec![format!("iCloud for Windows keeps only what is inside each file, so {one} stay behind; they need the Mac.")],
            [rest @ .., last] => vec![format!("iCloud for Windows keeps only what is inside each file, so {} and {last} stay behind; they need the Mac.", rest.join(", "))],
        }
    }

    /// Files sent before (remembered by their checksum) that are still in the folder are already there.
    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        for it in items.iter_mut() {
            if let Some(path) = &it.sent_as {
                if Path::new(path).starts_with(&self.root) && Path::new(path).exists() {
                    it.status = Status::AlreadyThere;
                }
            }
        }
        Ok(())
    }

    fn put(&self, a: &Asset, file: &Path, _live: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        if !self.root.is_dir() {
            return Err(format!("The iCloud for Windows folder {} isn't there.", self.root.display()));
        }
        std::fs::create_dir_all(&self.scratch).map_err(|e| format!("Can't make {}: {e}", self.scratch.display()))?;
        let part = self.scratch.join(format!("{}-{}.part", std::process::id(), crate::asset::leaf_name(&a.filename)));
        let copied = std::fs::copy(file, &part).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("Can't copy {}: {e}", a.filename)
        })?;
        // The capture date as modified time, set before iCloud sees the file.
        if let Some(t) = a.taken {
            if let Ok(f) = std::fs::File::options().write(true).open(&part) {
                let _ = f.set_modified(std::time::SystemTime::from(t));
            }
        }
        let target = free_name(&self.root, &a.filename);
        if std::fs::rename(&part, &target).is_err() {
            // Another drive: copy across (the modified time goes with the copy), then drop the part file.
            let r = std::fs::copy(&part, &target);
            let _ = std::fs::remove_file(&part);
            r.map_err(|e| format!("Can't write {}: {e}", target.display()))?;
            if let Some(t) = a.taken {
                if let Ok(f) = std::fs::File::options().write(true).open(&target) {
                    let _ = f.set_modified(std::time::SystemTime::from(t));
                }
            }
        }
        progress.fetch_add(copied, Ordering::Relaxed);
        Ok(Sent::new(target.to_string_lossy()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Origin;
    use crate::folder::FolderSource;
    use crate::transfer::Source;
    use chrono::{DateTime, Utc};

    fn photo(dir: &Path) -> (Asset, PathBuf) {
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let file = src.join("IMG_1.jpg");
        std::fs::write(&file, b"photo bytes").unwrap();
        let mut a = FolderSource::new(&src, None).list().unwrap().remove(0);
        a.origin = Origin::Immich("id".into());
        a.albums = vec!["Beach".into()];
        a.taken = Some(DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().with_timezone(&Utc));
        (a, file)
    }

    #[test]
    fn the_folder_is_in_pictures() {
        assert!(photos_folder(Path::new("C:/Users/me")).ends_with("Pictures/iCloud Photos/Photos"));
    }

    #[test]
    fn files_go_in_whole_with_the_capture_date_and_nothing_beside_them() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("iCloud Photos/Photos");
        std::fs::create_dir_all(&root).unwrap();
        let dest = ICloudFolderDestination { root: root.clone(), scratch: d.path().join("scratch") };
        let (a, file) = photo(d.path());
        let p = Arc::new(AtomicU64::new(0));
        let first = dest.put(&a, &file, None, &p).unwrap().id;
        assert_eq!(Path::new(&first), root.join("IMG_1.jpg"), "no album subfolder");
        assert_eq!(std::fs::read(&first).unwrap(), b"photo bytes");
        let mtime: DateTime<Utc> = std::fs::metadata(&first).unwrap().modified().unwrap().into();
        assert_eq!(mtime, a.taken.unwrap());
        let second = dest.put(&a, &file, None, &p).unwrap().id;
        assert_eq!(Path::new(&second), root.join("IMG_1 (1).jpg"), "never overwrites");
        let names: Vec<String> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into()).collect();
        assert_eq!(names.len(), 2, "no sidecars or part files in Apple's folder: {names:?}");
        assert_eq!(p.load(Ordering::Relaxed), 22);
    }

    #[test]
    fn a_file_sent_before_is_there_only_while_it_is_still_in_the_folder() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("Photos");
        std::fs::create_dir_all(&root).unwrap();
        let dest = ICloudFolderDestination { root: root.clone(), scratch: d.path().join("scratch") };
        let (a, file) = photo(d.path());
        let sent = dest.put(&a, &file, None, &Arc::new(AtomicU64::new(0))).unwrap().id;
        let item = |sent_as: Option<String>| Item { asset: a.clone(), selected: true, status: Status::Waiting, sha1: Some("abc".into()), sent_as };
        let mut items = vec![item(Some(sent.clone())), item(None), item(Some(file.to_string_lossy().into()))];
        dest.check(&mut items).unwrap();
        assert_eq!(items[0].status, Status::AlreadyThere);
        assert_eq!(items[1].status, Status::Waiting, "never sent: not there, even with the same name in the folder");
        assert_eq!(items[2].status, Status::Waiting, "a record pointing outside the folder doesn't count");
        std::fs::remove_file(&sent).unwrap();
        let mut items = vec![item(Some(sent))];
        dest.check(&mut items).unwrap();
        assert_eq!(items[0].status, Status::Waiting, "deleted since: sent again");
    }

    #[test]
    fn the_notice_names_what_stays_behind() {
        let d = tempfile::tempdir().unwrap();
        let dest = ICloudFolderDestination { root: d.path().into(), scratch: d.path().into() };
        let (mut a, _) = photo(d.path());
        assert_eq!(dest.drops(std::slice::from_ref(&a)), ["iCloud for Windows keeps only what is inside each file, so albums stay behind; they need the Mac."]);
        a.favorite = true;
        a.description = Some("Dinner".into());
        assert_eq!(dest.drops(&[a]), ["iCloud for Windows keeps only what is inside each file, so albums, favourites and descriptions stay behind; they need the Mac."]);
    }
}
