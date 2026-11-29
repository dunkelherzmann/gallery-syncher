//! Places a transfer can start from or go to, written as text for the command line (`folder:~/Pictures`,
//! `immich`, `immich:Beach,Family`) and turned into the engine's sources and destinations.

use crate::folder::{FolderDestination, FolderSource, ItemsSource};
use crate::immich::Server;
use crate::immich_route::{ImmichDestination, ImmichSource};
use crate::transfer::{Destination, Item, Source, Status};
use crate::asset::Kind;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Folder(PathBuf),
    /// Files and folders dropped on the window, read as one source. A source only.
    Files(Vec<PathBuf>),
    /// The current Immich server; album names to read (empty: everything). As a destination the albums are ignored:
    /// files go into albums named as at the source.
    Immich(Vec<String>),
    /// Google Takeout: archives (`.zip`, `.tgz`) or unpacked folders, read as one. A source only.
    Takeout(Vec<PathBuf>),
    /// The Mac's Photos library (iCloud Photos through Photos' own sync). As a source: also send the original of
    /// each edited photo when true.
    Photos(bool),
    /// Apple's data export of iCloud Photos: its `.zip` parts or the folders they unpack to. A source only.
    AppleExport(Vec<PathBuf>),
    /// Google Photos, through the user's own Google sign-in (spec 3.5). A destination only: Google lets an app read
    /// back only what it made. With an album name, everything goes into that one app-made album; without, into
    /// albums named as at the source.
    GooglePhotos(Option<String>),
    /// Google Drive, through the same Google sign-in (spec 3.6): into the app's folder Syncher at the top of Drive,
    /// a sub-folder per album. A destination only.
    GoogleDrive,
}

impl Place {
    /// `folder:<path>` (or a bare path), `immich`, `immich:<album>,<album>`, `takeout:<archive>,<archive>`.
    pub fn parse(text: &str) -> Result<Place, String> {
        if is_path(text) {
            return Ok(Place::Folder(expand(text)));
        }
        let (kind, rest) = text.split_once(':').unwrap_or((text, ""));
        match kind {
            "immich" => Ok(Place::Immich(rest.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect())),
            "folder" if !rest.is_empty() => Ok(Place::Folder(expand(rest))),
            "photos" | "icloud" => Ok(Place::Photos(rest == "edited-originals")),
            "google" | "google-photos" => Ok(Place::GooglePhotos(Some(rest.trim()).filter(|a| !a.is_empty()).map(String::from))),
            "drive" | "google-drive" => Ok(Place::GoogleDrive),
            "apple-export" if !rest.is_empty() => Ok(Place::AppleExport(rest.split(',').map(str::trim).filter(|s| !s.is_empty()).map(expand).collect())),
            "takeout" if !rest.is_empty() => Ok(Place::Takeout(rest.split(',').map(str::trim).filter(|s| !s.is_empty()).map(expand).collect())),
            _ => Err(format!("\"{text}\" isn't a place. Use folder:<path>, immich, immich:<album>,<album> or takeout:<archive>,<archive> or apple-export:<zip>,<zip> or photos or google or drive.")),
        }
    }

    pub fn same_kind(&self, other: &Place) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    pub fn needs_server(&self) -> bool {
        matches!(self, Place::Immich(_))
    }
}

/// A bare path: one with a separator, `.`, `~`, or a Windows drive letter (`C:\x`, `D:/x`), never a kind of place.
fn is_path(text: &str) -> bool {
    let b = text.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    drive || text.starts_with(['.', '~', '/', '\\']) || (!text.contains(':') && text.contains(['/', '\\']))
}

/// The home folder: `HOME`, or on Windows (where it is usually unset) `USERPROFILE`.
pub fn home() -> Option<PathBuf> {
    home_in(std::env::var_os("HOME"), std::env::var_os("USERPROFILE"))
}

fn home_in(home: Option<std::ffi::OsString>, profile: Option<std::ffi::OsString>) -> Option<PathBuf> {
    home.filter(|h| !h.is_empty()).or(profile.filter(|h| !h.is_empty())).map(PathBuf::from)
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        Some(rest) => home().unwrap_or_default().join(rest),
        None => PathBuf::from(p),
    }
}

/// Builds the engine's source for a place. `server` is the signed-in current server, when there is one.
pub fn source(place: &Place, server: Option<&Server>) -> Result<Arc<dyn Source>, String> {
    match place {
        Place::Folder(root) => {
            let types = server.and_then(|s| s.media_types().ok());
            Ok(Arc::new(FolderSource::new(root, types)))
        }
        Place::Files(items) => {
            let types = server.and_then(|s| s.media_types().ok());
            Ok(Arc::new(ItemsSource::new(items, types)))
        }
        Place::Immich(names) => {
            let server = server.ok_or(NOT_SIGNED_IN)?;
            let mut ids = Vec::new();
            if !names.is_empty() {
                let albums = server.albums()?;
                for n in names {
                    let a = albums.iter().find(|a| &a.name == n).ok_or_else(|| format!("There is no album named \"{n}\" on the server."))?;
                    ids.push(a.id.clone());
                }
            }
            Ok(Arc::new(ImmichSource::new(server.clone(), ids)))
        }
        Place::Takeout(inputs) => {
            if inputs.is_empty() {
                return Err("Choose the Takeout archives or folder first.".into());
            }
            let types = server.and_then(|s| s.media_types().ok());
            Ok(Arc::new(crate::takeout::TakeoutSource::new(inputs.clone(), types)))
        }
        // On Windows, iCloud Photos is the iCloud for Windows Photos folder, read like any folder.
        Place::Photos(_) if cfg!(windows) => {
            let types = server.and_then(|s| s.media_types().ok());
            Ok(Arc::new(FolderSource::new(&crate::icloud_folder::this_pc()?, types)))
        }
        Place::Photos(edited_originals) => Ok(Arc::new(crate::photos::PhotosSource { edited_originals: *edited_originals })),
        Place::AppleExport(inputs) => {
            let types = server.and_then(|s| s.media_types().ok());
            Ok(Arc::new(crate::apple_export::AppleExportSource::new(inputs.clone(), types)))
        }
        Place::GoogleDrive => Err("Google Drive is only a destination here. To bring Takeout archives from Drive, choose Google Takeout.".into()),
        Place::GooglePhotos(_) => Err("Google Photos is only a destination: Google lets an app read back only what it made. To bring photos from Google, use a Google Takeout.".into()),
    }
}

/// Builds the engine's destination. `google` is the signed-in Google account, when there is one.
pub fn destination(place: &Place, server: Option<&Server>, google: Option<&crate::store::GoogleAccount>, scratch: &Path) -> Result<Arc<dyn Destination>, String> {
    match place {
        Place::Folder(root) => Ok(Arc::new(FolderDestination { root: root.clone() })),
        Place::Immich(_) => {
            let server = server.ok_or(NOT_SIGNED_IN)?;
            Ok(Arc::new(ImmichDestination { server: server.clone(), scratch: scratch.join("sidecars") }))
        }
        Place::Photos(_) if cfg!(windows) => {
            Ok(Arc::new(crate::icloud_folder::ICloudFolderDestination { root: crate::icloud_folder::this_pc()?, scratch: scratch.join("icloud") }))
        }
        Place::Photos(_) => Ok(Arc::new(crate::photos::PhotosDestination::new(&scratch.join("photos")))),
        Place::Takeout(_) => Err("Google Takeout can only be a source. To send to Google Photos, choose Google Photos.".into()),
        Place::AppleExport(_) => Err("Apple's export can only be a source.".into()),
        Place::Files(_) => Err("Dropped files can only be a source.".into()),
        Place::GooglePhotos(one_album) => {
            let account = google.ok_or(NOT_SIGNED_IN_GOOGLE)?;
            let google = crate::google::Google::new(account.clone(), crate::google::Endpoints::from_env());
            let mut dest = crate::google::GooglePhotosDestination::new(google);
            dest.one_album = one_album.clone();
            Ok(Arc::new(dest))
        }
        Place::GoogleDrive => {
            let account = google.ok_or(NOT_SIGNED_IN_GOOGLE)?;
            Ok(Arc::new(crate::google::GoogleDriveDestination::new(crate::google::Google::new(account.clone(), crate::google::Endpoints::from_env()))))
        }
    }
}

pub const NOT_SIGNED_IN_GOOGLE: &str = "Not signed in to Google. Sign in first (gallery-syncher google-login).";
pub const NOT_SIGNED_IN: &str = "Not signed in to an Immich server. Sign in first (gallery-syncher login <url> --email <email>).";

/// The scan summary the window and `scan` show.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Summary {
    pub photos: usize,
    pub videos: usize,
    pub bytes: u64,
    pub already_there: usize,
    pub to_transfer: usize,
    pub done: usize,
    pub failed: usize,
}

pub fn summarise(items: &[Item]) -> Summary {
    let mut s = Summary::default();
    for i in items {
        match i.asset.kind {
            Kind::Photo => s.photos += 1,
            Kind::Video => s.videos += 1,
        }
        s.bytes += i.asset.size;
        match i.status {
            Status::AlreadyThere => s.already_there += 1,
            Status::Done => s.done += 1,
            Status::Failed(_) => {
                s.failed += 1;
                if i.selected {
                    s.to_transfer += 1
                }
            }
            _ if i.selected => s.to_transfer += 1,
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_parse_from_text() {
        assert_eq!(Place::parse("immich").unwrap(), Place::Immich(vec![]));
        assert_eq!(Place::parse("immich:Beach, Family").unwrap(), Place::Immich(vec!["Beach".into(), "Family".into()]));
        assert_eq!(Place::parse("folder:/tmp/x").unwrap(), Place::Folder("/tmp/x".into()));
        assert_eq!(Place::parse("./pics").unwrap(), Place::Folder("./pics".into()));
        assert_eq!(Place::parse("takeout:/a/t-001.zip, /a/t-002.zip").unwrap(), Place::Takeout(vec!["/a/t-001.zip".into(), "/a/t-002.zip".into()]));
        assert_eq!(Place::parse("apple-export:/a/Part 1.zip,~/b").unwrap(), Place::AppleExport(vec!["/a/Part 1.zip".into(), expand("~/b")]));
        assert!(Place::parse("apple-export:").is_err());
        assert_eq!(Place::parse("photos").unwrap(), Place::Photos(false));
        assert_eq!(Place::parse("photos:edited-originals").unwrap(), Place::Photos(true));
        assert!(Place::parse("dropbox").is_err());
        assert!(Place::parse("folder:").is_err());
        assert!(Place::Immich(vec![]).same_kind(&Place::Immich(vec!["a".into()])));
    }

    #[test]
    fn google_drive_is_a_destination_that_needs_a_google_sign_in() {
        assert_eq!(Place::parse("drive").unwrap(), Place::GoogleDrive);
        assert_eq!(Place::parse("google-drive").unwrap(), Place::GoogleDrive);
        assert!(!Place::GoogleDrive.needs_server());
        assert!(source(&Place::GoogleDrive, None).err().unwrap().contains("only a destination"));
        let d = tempfile::tempdir().unwrap();
        assert!(destination(&Place::GoogleDrive, None, None, d.path()).err().unwrap().contains("google-login"));
        let account = crate::store::GoogleAccount::default();
        assert_eq!(destination(&Place::GoogleDrive, None, Some(&account), d.path()).ok().unwrap().describe(), "Google Drive (Syncher)");
    }

    #[test]
    fn google_photos_is_a_destination_that_needs_a_google_sign_in() {
        assert_eq!(Place::parse("google").unwrap(), Place::GooglePhotos(None));
        assert_eq!(Place::parse("google-photos").unwrap(), Place::GooglePhotos(None));
        assert_eq!(Place::parse("google:Summer 2024").unwrap(), Place::GooglePhotos(Some("Summer 2024".into())));
        assert!(!Place::GooglePhotos(None).needs_server());
        let e = source(&Place::GooglePhotos(None), None).err().unwrap();
        assert!(e.contains("only a destination"), "{e}");
        let d = tempfile::tempdir().unwrap();
        let e = destination(&Place::GooglePhotos(None), None, None, d.path()).err().unwrap();
        assert!(e.contains("google-login"), "{e}");
        let account = crate::store::GoogleAccount { client_id: "c".into(), client_secret: "s".into(), refresh_token: "r".into(), ..Default::default() };
        let dest = destination(&Place::GooglePhotos(None), None, Some(&account), d.path()).ok().unwrap();
        assert_eq!(dest.describe(), "Google Photos");
    }

    #[test]
    fn windows_paths_are_folders() {
        // A drive letter is not a kind of place.
        assert_eq!(Place::parse(r"C:\Users\me\Pictures").unwrap(), Place::Folder(r"C:\Users\me\Pictures".into()));
        assert_eq!(Place::parse("D:/Photos").unwrap(), Place::Folder("D:/Photos".into()));
        assert_eq!(Place::parse(r"folder:C:\x").unwrap(), Place::Folder(r"C:\x".into()));
        assert_eq!(Place::parse(r"takeout:C:\a\t-001.zip,D:\t-002.tgz").unwrap(), Place::Takeout(vec![r"C:\a\t-001.zip".into(), r"D:\t-002.tgz".into()]));
        assert_eq!(Place::parse(r".\pics").unwrap(), Place::Folder(r".\pics".into()));
        assert_eq!(Place::parse(r"\\nas\photos").unwrap(), Place::Folder(r"\\nas\photos".into()));
    }

    #[test]
    fn the_home_folder_comes_from_userprofile_when_home_is_unset() {
        assert_eq!(home_in(None, Some("C:\\Users\\me".into())), Some(PathBuf::from("C:\\Users\\me")));
        assert_eq!(home_in(Some("/home/me".into()), Some("C:\\x".into())), Some(PathBuf::from("/home/me")));
        assert_eq!(home_in(None, None), None);
    }
}
