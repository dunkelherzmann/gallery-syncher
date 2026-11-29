//! The shared asset record every source fills and every destination reads (SPECIFICATION section 3).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Photo or video, from the file's extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Photo,
    Video,
}

/// A place on Earth, in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
}

/// Where the asset's bytes are read from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    /// A file on disk (a folder, an exported Photos resource, an unpacked Takeout).
    File(PathBuf),
    /// An asset on the Immich server, by id.
    Immich(String),
    /// A file inside an archive (a Takeout `.zip` or `.tgz`): the archive and the entry's path in it.
    Archive(PathBuf, String),
    /// A resource of an asset in the Mac's Photos library: the asset's id and the resource's type.
    Photos(String, i64),
}

/// One photo or video with everything the app knows about it. Sources fill what they know; destinations keep what
/// they can. The bytes are never changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub origin: Origin,
    /// The name it is saved or shown under (`IMG_0001.HEIC`).
    pub filename: String,
    /// Where it sits under the source, for folders (`2019/IMG_0001.HEIC`); the filename otherwise.
    pub relative: String,
    pub kind: Kind,
    pub size: u64,
    /// The file's modified time.
    pub modified: DateTime<Utc>,
    /// The capture date, when the source knows it apart from the file.
    pub taken: Option<DateTime<Utc>>,
    /// The date written inside the file (EXIF, a movie header), as media_date reads it: shown in the list, never
    /// sent as metadata (the file already carries it).
    #[serde(default)]
    pub inside_date: Option<chrono::NaiveDateTime>,
    pub location: Option<Location>,
    pub description: Option<String>,
    pub favorite: bool,
    /// Album names, in the source's order.
    pub albums: Vec<String>,
    /// An `.xmp` sidecar beside the file, when there is one.
    pub sidecar: Option<PathBuf>,
    /// Index (in the same list) of this still's Live Photo video, when it has one.
    pub live_video: Option<usize>,
    /// True for the video half of a Live Photo (uploaded hidden).
    pub is_live_video: bool,
    /// Video length in milliseconds, when known.
    pub duration_ms: Option<u64>,
    /// Archived: kept out of the timeline (Immich's archive, Google's archived flag).
    #[serde(default)]
    pub archived: bool,
}

impl Asset {
    /// The capture date if known, else the modified time: what goes into Immich's `fileCreatedAt`.
    pub fn created(&self) -> DateTime<Utc> {
        self.taken.unwrap_or(self.modified)
    }

    /// The date the list shows: the one inside the file, else the capture date the source knows, else the
    /// modified time; in this computer's time zone (an inside date is the camera's own clock).
    pub fn shown_date(&self) -> chrono::NaiveDateTime {
        self.inside_date.unwrap_or_else(|| self.created().with_timezone(&chrono::Local).naive_local())
    }

    /// True when anything beyond the bytes needs writing alongside the file (a sidecar).
    pub fn has_extra_metadata(&self) -> bool {
        self.taken.is_some() || self.location.is_some() || self.description.is_some() || self.favorite
    }
}

/// Photo and video extensions Immich accepts by default, used before the server's own list is known and for
/// destinations that aren't Immich. Lower case, with the dot.
pub const PHOTO_EXTENSIONS: &[&str] = &[
    ".3fr", ".ari", ".arw", ".avif", ".bmp", ".cap", ".cin", ".cr2", ".cr3", ".crw", ".dcr", ".dng", ".erf", ".fff",
    ".gif", ".heic", ".heif", ".hif", ".iiq", ".insp", ".jp2", ".jpe", ".jpeg", ".jpg", ".jxl", ".k25", ".kdc",
    ".mrw", ".nef", ".nrw", ".orf", ".ori", ".pef", ".png", ".psd", ".raf", ".raw", ".rw2", ".rwl", ".sr2", ".srf",
    ".srw", ".svg", ".tif", ".tiff", ".webp", ".x3f",
];
pub const VIDEO_EXTENSIONS: &[&str] = &[
    ".3gp", ".3gpp", ".avi", ".flv", ".insv", ".m2t", ".m2ts", ".m4v", ".mkv", ".mov", ".mp4", ".mpe", ".mpeg",
    ".mpg", ".mts", ".vob", ".webm", ".wmv",
];

/// The lower-case extension with its dot (`.heic`), or empty.
pub fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// A file name from elsewhere (a server, an archive) made safe to join to a folder: only its last part, with no
/// drive prefix or control characters, so it can't name a file outside that folder ("../x", "/etc/x", "C:x").
pub fn leaf_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = last.chars().map(|c| if c == ':' || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == "." || clean == ".." { "file".into() } else { clean.into() }
}

/// The name without its last extension.
pub fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 => &name[..i],
        _ => name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_and_stem_ignore_case_and_leading_dots() {
        assert_eq!(extension("IMG_1.HEIC"), ".heic");
        assert_eq!(extension(".hidden"), "");
        assert_eq!(extension("noext"), "");
        assert_eq!(stem("IMG_1.HEIC"), "IMG_1");
        assert_eq!(stem("a.b.mov"), "a.b");
    }

    #[test]
    fn leaf_name_keeps_a_server_name_inside_the_folder() {
        assert_eq!(leaf_name("IMG_1.HEIC"), "IMG_1.HEIC");
        assert_eq!(leaf_name("../../Library/LaunchAgents/x.plist"), "x.plist");
        assert_eq!(leaf_name("/etc/passwd"), "passwd");
        assert_eq!(leaf_name(r"..\..\Windows\evil.exe"), "evil.exe");
        assert_eq!(leaf_name("C:evil.jpg"), "C_evil.jpg");
        assert_eq!(leaf_name(".."), "file");
        assert_eq!(leaf_name(""), "file");
        assert_eq!(leaf_name("a/"), "file");
        assert_eq!(leaf_name("bad\u{0}name.jpg"), "bad_name.jpg");
    }
}
