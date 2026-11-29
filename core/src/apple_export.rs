//! Apple's data export of iCloud Photos as a source (SPECIFICATION 3.3): the `.zip` parts privacy.apple.com hands
//! out ("iCloud Photos Part 1 of 3.zip"), read in place, or the folders they unpack to. Each part holds the photos and
//! videos in `Photos/`, their details in `Photo Details*.csv` (favourite, hidden, deleted, original creation date)
//! and one CSV per album in `Albums/`. Location and description stay inside the files themselves: the export has no
//! column for them. Nothing is unpacked to disk in full: a file is pulled out of its archive only when it is sent.
//!
//! The format is known from the export's own files as other tools describe them (survey `icloud.md`); the reading
//! code is ours.

use crate::asset::{self, Asset, Origin};
use crate::immich::MediaTypes;
use crate::state::State;
use crate::takeout::TakeoutSource;
use crate::transfer::Source;
use chrono::{DateTime, NaiveDateTime, TimeZone, Utc};
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

/// One row of `Photo Details.csv`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub favorite: bool,
    pub hidden: bool,
    pub deleted: bool,
    pub created: Option<DateTime<Utc>>,
}

/// A file found in the export: media, or a CSV with its text.
struct Entry {
    /// The part it belongs to: its archive (or input folder) and the folder above `Photos/` or `Albums/`, so the
    /// details of two parts that both hold an `IMG_0001.HEIC` don't get mixed up.
    part: String,
    /// The folder it sits in (`Photos`, `Albums`).
    dir: String,
    name: String,
    size: u64,
    modified: DateTime<Utc>,
    origin: Origin,
    text: Option<String>,
}

pub struct AppleExportSource {
    pub inputs: Vec<PathBuf>,
    pub types: MediaTypes,
    /// Reads the bytes of an archived file the way Google Takeout's are read (same `.zip` handling).
    archives: TakeoutSource,
    notes: Mutex<Vec<String>>,
}

impl AppleExportSource {
    pub fn new(inputs: Vec<PathBuf>, types: Option<MediaTypes>) -> AppleExportSource {
        let types = types.unwrap_or_else(|| MediaTypes {
            image: asset::PHOTO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            video: asset::VIDEO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
        });
        AppleExportSource { archives: TakeoutSource::new(inputs.clone(), Some(types.clone())), inputs, types, notes: Mutex::new(Vec::new()) }
    }

    fn wanted(&self, name: &str) -> bool {
        let ext = asset::extension(name);
        ext == ".csv" || self.types.kind(&ext).is_some()
    }

    fn read_input(&self, input: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        if input.is_dir() {
            self.read_folder(input, out)
        } else if input.to_string_lossy().to_lowercase().ends_with(".zip") {
            self.read_zip(input, out)
        } else {
            Err(format!("{} isn't part of Apple's export (a .zip file or the folder it unpacks to).", input.display()))
        }
    }

    fn read_folder(&self, root: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        let walker = walkdir::WalkDir::new(root).sort_by_file_name().into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for e in walker {
            let e = e.map_err(|e| format!("Can't read part of the folder: {e}"))?;
            let name = e.file_name().to_string_lossy().to_string();
            if !e.file_type().is_file() || !self.wanted(&name) {
                continue;
            }
            let meta = e.metadata().map_err(|e| e.to_string())?;
            let relative = e.path().strip_prefix(root).unwrap_or(e.path()).to_string_lossy().replace('\\', "/");
            let (part, dir) = place_of(&root.to_string_lossy(), &relative);
            let text = (asset::extension(&name) == ".csv").then(|| std::fs::read_to_string(e.path()).unwrap_or_default());
            let modified = meta.modified().map(DateTime::from).unwrap_or_else(|_| Utc::now());
            out.push(Entry { part, dir, name, size: meta.len(), modified, origin: Origin::File(e.path().to_path_buf()), text });
        }
        Ok(())
    }

    fn read_zip(&self, archive: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        let bad = |e: &dyn std::fmt::Display| format!("Can't read {}: {e}", archive.display());
        let f = std::fs::File::open(archive).map_err(|e| bad(&e))?;
        let mut zip = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| bad(&e))?;
        for i in 0..zip.len() {
            let (path, size, modified) = {
                let e = zip.by_index_raw(i).map_err(|e| bad(&e))?;
                if e.is_dir() {
                    continue;
                }
                let modified = e.last_modified().and_then(|t| Utc.with_ymd_and_hms(t.year() as i32, t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32, t.second() as u32).single());
                (e.name().map_err(|e| bad(&e))?.to_string(), e.size(), modified.unwrap_or_else(Utc::now))
            };
            let name = path.rsplit(['/', '\\']).next().unwrap_or_default().to_string();
            if !self.wanted(&name) || name.starts_with("._") || path.contains("__MACOSX") {
                continue;
            }
            let text = if asset::extension(&name) == ".csv" {
                let mut s = String::new();
                zip.by_index(i).map_err(|e| bad(&e))?.read_to_string(&mut s).map_err(|e| bad(&e))?;
                Some(s)
            } else {
                None
            };
            let (part, dir) = place_of(&archive.to_string_lossy(), &path);
            out.push(Entry { part, dir, name, size, modified, origin: Origin::Archive(archive.to_path_buf(), path), text });
        }
        Ok(())
    }
}

/// The part (`<input>!<folder above Photos/>`) and the folder an entry at `relative` inside `input` sits in.
fn place_of(input: &str, relative: &str) -> (String, String) {
    let parts: Vec<&str> = relative.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    let dir = if parts.len() >= 2 { parts[parts.len() - 2].to_string() } else { String::new() };
    let above = if parts.len() >= 3 { parts[..parts.len() - 2].join("/") } else { String::new() };
    (format!("{input}!{above}"), dir)
}

/// Splits CSV text into rows of fields (quoted fields may hold commas, quotes and line breaks).
pub fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                if row.iter().any(|f| !f.trim().is_empty()) {
                    rows.push(std::mem::take(&mut row));
                }
                row.clear();
            }
            _ => field.push(c),
        }
    }
    row.push(field);
    if row.iter().any(|f| !f.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

/// Apple's export writes dates in English, to the minute, in GMT: "Saturday June 4,2022 12:11 PM GMT".
pub fn parse_date(text: &str) -> Option<DateTime<Utc>> {
    let mut t = text.trim();
    // The weekday first, when there is one.
    if let Some((first, rest)) = t.split_once(' ') {
        if first.chars().all(char::is_alphabetic) && rest.split_once(' ').is_some_and(|(month, _)| month.chars().all(char::is_alphabetic)) {
            t = rest;
        }
    }
    let t = t.trim_end_matches(" GMT").trim_end_matches(" UTC").replace(", ", ",");
    ["%B %d,%Y %I:%M %p", "%B %d,%Y %H:%M", "%B %d,%Y %I:%M:%S %p"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(&t, f).ok())
        .map(|n| Utc.from_utc_datetime(&n))
}

/// Reads one `Photo Details.csv` into rows by file name. Columns are found by their heading, not their place.
pub fn read_details(text: &str) -> Vec<(String, Details)> {
    let rows = csv_rows(text);
    let Some((head, body)) = rows.split_first() else { return Vec::new() };
    let col = |name: &str| head.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let Some(img) = col("imgName") else { return Vec::new() };
    let (fav, hidden, deleted, created) = (col("favorite"), col("hidden"), col("deleted"), col("originalCreationDate"));
    let yes = |row: &Vec<String>, c: Option<usize>| c.and_then(|c| row.get(c)).is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "yes" | "true" | "1"));
    body.iter()
        .filter_map(|row| {
            let name = row.get(img)?.trim().to_string();
            (!name.is_empty()).then(|| {
                // Apple doesn't quote the date, so its comma can split it over two fields.
                let created = created.and_then(|c| {
                    let one = row.get(c)?;
                    parse_date(one).or_else(|| parse_date(&format!("{one},{}", row.get(c + 1)?)))
                });
                (name, Details { favorite: yes(row, fav), hidden: yes(row, hidden), deleted: yes(row, deleted), created })
            })
        })
        .collect()
}

/// Reads an album's CSV: the file names it holds, under an `Images` heading when there is one.
pub fn read_album(text: &str) -> Vec<String> {
    let rows = csv_rows(text);
    let start = usize::from(rows.first().and_then(|r| r.first()).is_some_and(|h| h.trim().eq_ignore_ascii_case("images")));
    rows.iter().skip(start).filter_map(|r| r.first()).map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect()
}

impl Source for AppleExportSource {
    fn describe(&self) -> String {
        format!("Apple's export ({} part{})", self.inputs.len(), if self.inputs.len() == 1 { "" } else { "s" })
    }

    fn notes(&self) -> Vec<String> {
        self.notes.lock().unwrap().clone()
    }

    fn list(&self) -> Result<Vec<Asset>, String> {
        if self.inputs.is_empty() {
            return Err("Choose the parts of Apple's export first.".into());
        }
        let mut entries = Vec::new();
        for input in &self.inputs {
            self.read_input(input, &mut entries)?;
        }
        // The details of each file, by name, with the part they came from.
        let mut details: HashMap<String, Vec<(String, Details)>> = HashMap::new();
        let mut albums: Vec<(String, Vec<String>)> = Vec::new();
        for e in entries.iter().filter(|e| e.text.is_some()) {
            let text = e.text.as_deref().unwrap_or_default();
            if e.dir.eq_ignore_ascii_case("Albums") {
                albums.push((asset::stem(&e.name).to_string(), read_album(text)));
            } else {
                for (name, d) in read_details(text) {
                    details.entry(name).or_default().push((e.part.clone(), d));
                }
            }
        }
        albums.sort_by(|a, b| a.0.cmp(&b.0));
        let mut in_albums: HashMap<&str, Vec<String>> = HashMap::new();
        for (album, names) in &albums {
            for n in names {
                in_albums.entry(n.as_str()).or_default().push(album.clone());
            }
        }
        let mut out = Vec::new();
        let mut unknown = 0usize;
        for e in entries.iter().filter(|e| e.text.is_none()) {
            let Some(kind) = self.types.kind(&asset::extension(&e.name)) else { continue };
            // This part's row; another part's only when it is the one row with that name.
            let row = details.get(&e.name).and_then(|rows| rows.iter().find(|(p, _)| *p == e.part).or(if rows.len() == 1 { rows.first() } else { None })).map(|(_, d)| d.clone());
            if row.as_ref().is_some_and(|d| d.deleted) {
                continue;
            }
            if row.is_none() {
                unknown += 1;
            }
            let d = row.unwrap_or_default();
            out.push(Asset {
                origin: e.origin.clone(),
                filename: e.name.clone(),
                relative: if e.dir.is_empty() { e.name.clone() } else { format!("{}/{}", e.dir, e.name) },
                kind,
                size: e.size,
                // The export's creation date is to the minute only: it stands in for the file's own time, so a date
                // inside the file (EXIF) still wins wherever the destination reads one.
                modified: d.created.unwrap_or(e.modified),
                taken: None,
                location: None,
                description: None,
                favorite: d.favorite,
                albums: in_albums.get(e.name.as_str()).cloned().unwrap_or_default(),
                sidecar: None,
                live_video: None,
                is_live_video: false,
                inside_date: match &e.origin {
                    Origin::File(p) => crate::media_date::read(p),
                    _ => None,
                },
                duration_ms: None,
                archived: d.hidden,
            });
        }
        crate::folder::pair_live_photos(&mut out);
        let mut notes = Vec::new();
        if unknown > 0 {
            notes.push(format!("{unknown} file{} not in the export's details; {} sent with {} file dates.", if unknown == 1 { " is" } else { "s are" }, if unknown == 1 { "it is" } else { "they are" }, if unknown == 1 { "its" } else { "their" }));
        }
        *self.notes.lock().unwrap() = notes;
        Ok(out)
    }

    fn sha1(&self, asset: &Asset, state: &Mutex<State>) -> Option<String> {
        self.archives.sha1(asset, state)
    }

    fn fetch(&self, asset: &Asset, scratch: &Path, progress: &Arc<AtomicU64>) -> Result<PathBuf, String> {
        self.archives.fetch(asset, scratch, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn dates_in_apples_english_form_read_as_gmt() {
        let d = parse_date("Saturday June 4,2022 12:11 PM GMT").unwrap();
        assert_eq!(d, Utc.with_ymd_and_hms(2022, 6, 4, 12, 11, 0).unwrap());
        assert_eq!(parse_date("Monday December 25, 2023 7:05 AM GMT"), Some(Utc.with_ymd_and_hms(2023, 12, 25, 7, 5, 0).unwrap()));
        assert_eq!(parse_date("not a date"), None);
        assert_eq!(parse_date(""), None);
    }

    #[test]
    fn csv_rows_keep_quoted_commas_and_skip_blank_lines() {
        let rows = csv_rows("\u{feff}a,\"b, c\",\"say \"\"hi\"\"\"\r\n\r\nx,y,z\n");
        assert_eq!(rows, vec![vec!["a", "b, c", "say \"hi\""], vec!["x", "y", "z"]]);
    }

    #[test]
    fn details_are_read_by_their_headings() {
        let text = "imgName,fileChecksum,favorite,hidden,deleted,originalCreationDate,viewCount,importDate\nIMG_1.HEIC,abc=,yes,no,no,Saturday June 4,2022 12:11 PM GMT,3,\n";
        let rows = read_details(text);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "IMG_1.HEIC");
        assert!(rows[0].1.favorite && !rows[0].1.hidden && !rows[0].1.deleted);
        assert_eq!(rows[0].1.created, Some(Utc.with_ymd_and_hms(2022, 6, 4, 12, 11, 0).unwrap()));
        assert_eq!(read_album("Images\nIMG_1.HEIC\nIMG_2.MOV\n"), vec!["IMG_1.HEIC", "IMG_2.MOV"]);
        assert_eq!(read_album(""), Vec::<String>::new());
    }

    fn details_csv(rows: &[(&str, &str, &str, &str, &str)]) -> String {
        let mut s = String::from("imgName,fileChecksum,favorite,hidden,deleted,originalCreationDate,viewCount,importDate\n");
        for (name, fav, hidden, deleted, date) in rows {
            s.push_str(&format!("{name},c2hh,{fav},{hidden},{deleted},\"{date}\",0,\"{date}\"\n"));
        }
        s
    }

    /// Two parts of an export: the first as a folder, the second as a zip. Each has an IMG_0001.HEIC of its own.
    fn export(root: &Path) -> Vec<PathBuf> {
        let jpg = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.jpg")).unwrap();
        let one = root.join("iCloud Photos Part 1 of 2");
        std::fs::create_dir_all(one.join("Photos")).unwrap();
        std::fs::create_dir_all(one.join("Albums")).unwrap();
        std::fs::write(one.join("Photos/IMG_0001.HEIC"), &jpg).unwrap();
        std::fs::write(one.join("Photos/IMG_0001.MOV"), b"live half").unwrap();
        std::fs::write(one.join("Photos/IMG_0002.JPG"), &jpg).unwrap();
        std::fs::write(one.join("Photos/GONE.JPG"), b"deleted").unwrap();
        std::fs::write(one.join("Photos/NODETAILS.JPG"), b"no row").unwrap();
        std::fs::write(
            one.join("Photos/Photo Details.csv"),
            details_csv(&[
                ("IMG_0001.HEIC", "yes", "no", "no", "Saturday June 4,2022 12:11 PM GMT"),
                ("IMG_0001.MOV", "no", "no", "no", "Saturday June 4,2022 12:11 PM GMT"),
                ("IMG_0002.JPG", "no", "yes", "no", "Monday December 25,2023 7:05 AM GMT"),
                ("GONE.JPG", "no", "no", "yes", "Monday December 25,2023 7:05 AM GMT"),
            ]),
        )
        .unwrap();
        std::fs::write(one.join("Albums/Beach, 2022.csv"), "Images\nIMG_0001.HEIC\nIMG_0003.JPG\n").unwrap();
        let zip_path = root.join("iCloud Photos Part 2 of 2.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        let mut other = jpg.clone();
        other.extend_from_slice(b"part two");
        for (name, bytes) in [
            ("iCloud Photos Part 2 of 2/Photos/IMG_0001.HEIC", other),
            ("iCloud Photos Part 2 of 2/Photos/IMG_0003.JPG", jpg),
            ("iCloud Photos Part 2 of 2/Photos/Photo Details-1.csv", details_csv(&[("IMG_0001.HEIC", "no", "no", "no", "Sunday January 1,2017 9:00 AM GMT"), ("IMG_0003.JPG", "no", "no", "no", "Sunday January 1,2017 9:30 PM GMT")]).into_bytes()),
            ("__MACOSX/iCloud Photos Part 2 of 2/Photos/._IMG_0003.JPG", b"junk".to_vec()),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(&bytes).unwrap();
        }
        z.finish().unwrap();
        vec![root.to_path_buf(), zip_path]
    }

    #[test]
    fn an_export_in_parts_gives_each_file_its_own_details_and_albums() {
        let d = tempfile::tempdir().unwrap();
        let inputs = export(d.path());
        // The folder input holds the zip too; only the folder's own files are read from it.
        let src = AppleExportSource::new(inputs, None);
        let assets = src.list().unwrap();
        let find = |rel: &str| assets.iter().find(|a| a.relative == rel && matches!(a.origin, Origin::File(_))).unwrap_or_else(|| panic!("{rel} missing"));
        let zipped = |name: &str| assets.iter().find(|a| a.filename == name && matches!(a.origin, Origin::Archive(..))).unwrap_or_else(|| panic!("{name} missing from the zip"));

        assert!(!assets.iter().any(|a| a.filename == "GONE.JPG"), "a deleted photo is left out");
        assert!(!assets.iter().any(|a| a.filename.starts_with("._")), "the Mac's resource forks are left out");
        let one = find("Photos/IMG_0001.HEIC");
        assert!(one.favorite);
        assert_eq!(one.modified, Utc.with_ymd_and_hms(2022, 6, 4, 12, 11, 0).unwrap());
        assert_eq!(one.taken, None, "the file's own date stays in charge");
        assert_eq!(one.albums, vec!["Beach, 2022"]);
        let live = one.live_video.expect("HEIC and MOV of the same name are a Live Photo");
        assert!(assets[live].is_live_video);
        assert!(find("Photos/IMG_0002.JPG").archived, "hidden in Photos is archived in Immich");

        // Part two's IMG_0001.HEIC has its own row: not a favourite, its own date.
        let two = zipped("IMG_0001.HEIC");
        assert!(!two.favorite);
        assert_eq!(two.modified, Utc.with_ymd_and_hms(2017, 1, 1, 9, 0, 0).unwrap());
        assert_eq!(zipped("IMG_0003.JPG").albums, vec!["Beach, 2022"], "albums cover every part");
        assert_eq!(zipped("IMG_0003.JPG").modified, Utc.with_ymd_and_hms(2017, 1, 1, 21, 30, 0).unwrap());
        assert_eq!(src.notes(), vec!["1 file is not in the export's details; it is sent with its file dates."]);

        // A zipped file comes out whole, and its SHA-1 is the file's.
        let scratch = d.path().join("scratch");
        let state = Mutex::new(State::load(&d.path().join("state.json")).unwrap());
        let out = src.fetch(two, &scratch.join("x"), &Arc::new(AtomicU64::new(0))).unwrap();
        assert!(std::fs::read(&out).unwrap().ends_with(b"part two"));
        assert_eq!(src.sha1(two, &state), Some(crate::state::sha1_file(&out).unwrap()));
    }

    #[test]
    fn a_file_that_isnt_part_of_an_export_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("notes.txt");
        std::fs::write(&f, "x").unwrap();
        assert!(AppleExportSource::new(vec![f], None).list().unwrap_err().contains("isn't part of Apple's export"));
        assert!(AppleExportSource::new(vec![], None).list().is_err());
    }
}
