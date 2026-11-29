//! Google Takeout as a source (SPECIFICATION 3.4): `.zip` and `.tgz` archives read in place, or an unpacked folder.
//! Each photo or video is matched to its JSON file by our own rules (`takeout_match`); archives split across
//! several parts are read as one. Nothing is unpacked to disk in full: a file is pulled out of its archive only when
//! it is sent, and deleted after.

use crate::asset::{self, Asset, Location, Origin};
use crate::immich::MediaTypes;
use crate::state::State;
use crate::takeout_match::{self, fold, Json, Outcome, Trust};
use crate::transfer::Source;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

/// Where an entry's bytes are.
#[derive(Clone, Debug)]
enum At {
    File(PathBuf),
    Zip(PathBuf, String),
    /// A `.tgz` archive and the entry's path.
    Tar(PathBuf, String),
}

#[derive(Clone, Debug)]
struct Entry {
    /// The folder the file sits in (`Photos from 2019`, an album's name).
    dir: String,
    name: String,
    size: u64,
    modified: DateTime<Utc>,
    at: At,
    /// A JSON file's text.
    text: Option<String>,
}

/// What a photo's JSON file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub title: Option<String>,
    pub taken: Option<DateTime<Utc>>,
    pub description: Option<String>,
    pub location: Option<Location>,
    pub favorite: bool,
    pub archived: bool,
    pub trashed: bool,
}

/// Reads a Takeout JSON file. `None` for an album's metadata file (it has a title but no capture time).
pub fn read_json(text: &str) -> Result<Option<Meta>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let title = v.get("title").and_then(Value::as_str).map(str::to_string);
    let taken_field = v.get("photoTakenTime");
    if taken_field.is_none() && v.get("url").is_none() {
        return Ok(None);
    }
    let stamp = |f: Option<&Value>| -> Option<DateTime<Utc>> {
        let t = f?.get("timestamp")?;
        let secs = t.as_i64().or_else(|| t.as_str()?.trim().parse().ok())?;
        (secs != 0).then(|| Utc.timestamp_opt(secs, 0).single()).flatten()
    };
    let place = |k: &str| -> Option<Location> {
        let g = v.get(k)?;
        let (lat, lon) = (g.get("latitude")?.as_f64()?, g.get("longitude")?.as_f64()?);
        (lat != 0.0 || lon != 0.0).then_some(Location { latitude: lat, longitude: lon })
    };
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    Ok(Some(Meta {
        title,
        taken: stamp(taken_field).or_else(|| stamp(v.get("creationTime"))),
        description: v.get("description").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()).map(str::to_string),
        location: place("geoDataExif").or_else(|| place("geoData")),
        favorite: flag("favorited"),
        archived: flag("archived"),
        trashed: flag("trashed"),
    }))
}

/// A request to the thread that reads one `.tgz` archive from start to end.
struct TarRequest {
    index: usize,
    to: PathBuf,
    progress: Arc<AtomicU64>,
    reply: Sender<Result<(), String>>,
}

pub struct TakeoutSource {
    /// Archives (`.zip`, `.tgz`, `.tar.gz`) and unpacked folders, read as one Takeout.
    pub inputs: Vec<PathBuf>,
    pub types: MediaTypes,
    /// SHA-1 of each `.tgz` entry, worked out while listing (a `.tgz` can only be read from the start).
    tar_sums: Mutex<HashMap<(PathBuf, String), String>>,
    tar_index: Mutex<HashMap<(PathBuf, String), usize>>,
    tar_media: Mutex<HashMap<PathBuf, HashSet<usize>>>,
    tars: Mutex<HashMap<PathBuf, Sender<TarRequest>>>,
    notes: Mutex<Vec<String>>,
    /// The footer's line while the archives are read.
    reading: Mutex<Option<(String, String, f32)>>,
}

impl TakeoutSource {
    pub fn new(inputs: Vec<PathBuf>, types: Option<MediaTypes>) -> TakeoutSource {
        let types = types.unwrap_or_else(|| MediaTypes {
            image: asset::PHOTO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            video: asset::VIDEO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
        });
        TakeoutSource {
            inputs,
            types,
            tar_sums: Mutex::new(HashMap::new()),
            tar_index: Mutex::new(HashMap::new()),
            tar_media: Mutex::new(HashMap::new()),
            tars: Mutex::new(HashMap::new()),
            notes: Mutex::new(Vec::new()),
            reading: Mutex::new(None),
        }
    }

    fn wanted(&self, name: &str) -> bool {
        let ext = asset::extension(name);
        ext == ".json" || self.types.kind(&ext).is_some()
    }

    fn read_input(&self, input: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        let lower = input.to_string_lossy().to_lowercase();
        if input.is_dir() {
            self.read_folder(input, out)
        } else if lower.ends_with(".zip") {
            self.read_zip(input, out)
        } else if lower.ends_with(".tgz") || lower.ends_with(".tar.gz") {
            self.read_tar(input, out)
        } else {
            Err(format!("{} isn't a Takeout archive (.zip or .tgz) or folder.", input.display()))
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
            let dir = e.path().parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let text = (asset::extension(&name) == ".json").then(|| std::fs::read_to_string(e.path()).unwrap_or_default());
            out.push(Entry { dir, name, size: meta.len(), modified: meta.modified().map(DateTime::from).unwrap_or_else(|_| Utc::now()), at: At::File(e.path().to_path_buf()), text });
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
                let modified = e.last_modified().and_then(zip_time).unwrap_or_else(Utc::now);
                (e.name().map_err(|e| bad(&e))?.to_string(), e.size(), modified)
            };
            let (dir, name) = split_path(&path);
            if !self.wanted(&name) {
                continue;
            }
            let text = if asset::extension(&name) == ".json" {
                let mut s = String::new();
                zip.by_index(i).map_err(|e| bad(&e))?.read_to_string(&mut s).map_err(|e| bad(&e))?;
                Some(s)
            } else {
                None
            };
            out.push(Entry { dir, name, size, modified, at: At::Zip(archive.to_path_buf(), path), text });
        }
        Ok(())
    }

    /// Reads a `.tgz` once from start to end: the JSON files' text, and each photo's SHA-1 on the way.
    fn read_tar(&self, archive: &Path, out: &mut Vec<Entry>) -> Result<(), String> {
        let bad = |e: &dyn std::fmt::Display| format!("Can't read {}: {e}", archive.display());
        let f = std::fs::File::open(archive).map_err(|e| bad(&e))?;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(f)));
        let mut media = HashSet::new();
        for (index, e) in tar.entries().map_err(|e| bad(&e))?.enumerate() {
            let mut e = e.map_err(|e| bad(&e))?;
            if !e.header().entry_type().is_file() {
                continue;
            }
            let path = e.path().map_err(|e| bad(&e))?.to_string_lossy().to_string();
            let (dir, name) = split_path(&path);
            if !self.wanted(&name) {
                continue;
            }
            let size = e.header().size().unwrap_or(0);
            let modified = e.header().mtime().ok().and_then(|t| Utc.timestamp_opt(t as i64, 0).single()).unwrap_or_else(Utc::now);
            let text = if asset::extension(&name) == ".json" {
                let mut s = String::new();
                e.read_to_string(&mut s).map_err(|e| bad(&e))?;
                Some(s)
            } else {
                let sum = sha1_of(&mut e).map_err(|e| bad(&e))?;
                let key = (archive.to_path_buf(), path.clone());
                self.tar_sums.lock().unwrap().insert(key.clone(), sum);
                self.tar_index.lock().unwrap().insert(key, index);
                media.insert(index);
                None
            };
            out.push(Entry { dir, name, size, modified, at: At::Tar(archive.to_path_buf(), path), text });
        }
        self.tar_media.lock().unwrap().insert(archive.to_path_buf(), media);
        Ok(())
    }

    /// Asks the archive's reading thread for one entry, starting the thread the first time.
    fn fetch_tar(&self, archive: &Path, entry: &str, to: &Path, progress: &Arc<AtomicU64>) -> Result<(), String> {
        let index = *self.tar_index.lock().unwrap().get(&(archive.to_path_buf(), entry.to_string())).ok_or("That file isn't in the archive.")?;
        let tx = {
            let mut tars = self.tars.lock().unwrap();
            tars.entry(archive.to_path_buf())
                .or_insert_with(|| {
                    let (tx, rx) = channel::<TarRequest>();
                    let media = self.tar_media.lock().unwrap().get(archive).cloned().unwrap_or_default();
                    let (archive, store) = (archive.to_path_buf(), to.parent().and_then(Path::parent).unwrap_or(Path::new(".")).join("tar-ahead"));
                    std::thread::spawn(move || tar_reader(archive, rx, media, store));
                    tx
                })
                .clone()
        };
        let (reply, answer) = channel();
        tx.send(TarRequest { index, to: to.to_path_buf(), progress: progress.clone(), reply }).map_err(|_| "The archive reader stopped.".to_string())?;
        answer.recv().map_err(|_| "The archive reader stopped.".to_string())?
    }
}

/// The thread that reads one `.tgz`. Requests come roughly in the archive's order (three at a time); a photo
/// passed on the way to a later one is kept aside (at most eight) for the request that is surely coming, and a
/// request for one already passed and not kept starts the archive again.
fn tar_reader(archive: PathBuf, rx: std::sync::mpsc::Receiver<TarRequest>, media: HashSet<usize>, store: PathBuf) {
    let mut ahead: VecDeque<(usize, PathBuf)> = VecDeque::new();
    let mut served: HashSet<usize> = HashSet::new();
    let mut pending: Option<TarRequest> = None;
    let _ = std::fs::create_dir_all(&store);
    'open: loop {
        let Ok(f) = std::fs::File::open(&archive) else { break };
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(BufReader::new(f)));
        let Ok(entries) = tar.entries() else { break };
        let mut entries = entries.enumerate();
        let mut pos = 0usize;
        loop {
            let req = match pending.take() {
                Some(r) => r,
                None => match rx.recv() {
                    Ok(r) => r,
                    Err(_) => break 'open,
                },
            };
            if let Some(k) = ahead.iter().position(|(i, _)| *i == req.index) {
                let (_, kept) = ahead.remove(k).unwrap();
                let r = std::fs::rename(&kept, &req.to).or_else(|_| std::fs::copy(&kept, &req.to).map(|_| ())).map_err(|e| e.to_string());
                let _ = std::fs::remove_file(&kept);
                if let Ok(m) = std::fs::metadata(&req.to) {
                    req.progress.fetch_add(m.len(), Ordering::Relaxed);
                }
                served.insert(req.index);
                let _ = req.reply.send(r);
                continue;
            }
            if req.index < pos {
                pending = Some(req);
                continue 'open;
            }
            loop {
                let Some((i, e)) = entries.next() else {
                    let _ = req.reply.send(Err("That file isn't in the archive any more.".into()));
                    break;
                };
                pos = i + 1;
                let mut e = match e {
                    Ok(e) => e,
                    Err(err) => {
                        let _ = req.reply.send(Err(format!("Can't read {}: {err}", archive.display())));
                        break;
                    }
                };
                if i == req.index {
                    let r = copy_out(&mut e, &req.to, &req.progress);
                    served.insert(i);
                    let _ = req.reply.send(r);
                    break;
                }
                if media.contains(&i) && !served.contains(&i) {
                    if ahead.len() >= 8 {
                        if let Some((_, old)) = ahead.pop_front() {
                            let _ = std::fs::remove_file(old);
                        }
                    }
                    let kept = store.join(i.to_string());
                    if copy_out(&mut e, &kept, &Arc::new(AtomicU64::new(0))).is_ok() {
                        ahead.push_back((i, kept));
                    }
                }
            }
        }
    }
    for (_, p) in ahead {
        let _ = std::fs::remove_file(p);
    }
}

/// `Takeout/Google Photos/Photos from 2019/IMG.jpg` → (`Photos from 2019`, `IMG.jpg`).
fn split_path(path: &str) -> (String, String) {
    let parts: Vec<&str> = path.trim_end_matches('/').split(['/', '\\']).collect();
    let name = parts.last().copied().unwrap_or_default().to_string();
    let dir = if parts.len() >= 2 { parts[parts.len() - 2].to_string() } else { String::new() };
    (dir, name)
}

fn zip_time(t: zip::DateTime) -> Option<DateTime<Utc>> {
    Utc.with_ymd_and_hms(t.year() as i32, t.month() as u32, t.day() as u32, t.hour() as u32, t.minute() as u32, t.second() as u32).single()
}

fn sha1_of(r: &mut dyn Read) -> std::io::Result<String> {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Copies an archive entry to `to` (a `.part` file first), counting the bytes.
fn copy_out(r: &mut dyn Read, to: &Path, progress: &Arc<AtomicU64>) -> Result<(), String> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let part = to.with_extension("part");
    let mut f = std::fs::File::create(&part).map_err(|e| format!("Can't write {}: {e}", part.display()))?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = r.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| if e.raw_os_error() == Some(28) { "Failed: disk full".to_string() } else { e.to_string() })?;
        progress.fetch_add(n as u64, Ordering::Relaxed);
    }
    drop(f);
    std::fs::rename(&part, to).map_err(|e| e.to_string())
}

/// Folders Takeout fills with deleted items, in the languages seen so far.
const TRASH: [&str; 8] = ["Trash", "Bin", "Papelera", "Corbeille", "Papierkorb", "Cestino", "Lixeira", "Prullenbak"];

impl Source for TakeoutSource {
    fn describe(&self) -> String {
        format!("{} Takeout archive{}", self.inputs.len(), if self.inputs.len() == 1 { "" } else { "s" })
    }

    fn notes(&self) -> Vec<String> {
        self.notes.lock().unwrap().clone()
    }

    fn progress(&self) -> Option<(String, String, f32)> {
        self.reading.lock().unwrap().clone()
    }

    fn list(&self) -> Result<Vec<Asset>, String> {
        let mut entries = Vec::new();
        let n = self.inputs.len();
        for (k, input) in self.inputs.iter().enumerate() {
            let name = input.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let what = if input.is_dir() { "folder" } else { "archive" };
            *self.reading.lock().unwrap() = Some((format!("Reading {what} {} of {n} · {name}", k + 1), "Reading the files".into(), k as f32 / n as f32));
            let r = self.read_input(input, &mut entries);
            if r.is_err() {
                *self.reading.lock().unwrap() = None;
            }
            r?;
        }
        *self.reading.lock().unwrap() = Some((format!("Read {n} {}", if n == 1 { "archive" } else { "archives" }), "Matching photos with their JSON files".into(), 1.0));
        // One Takeout may be split over several archives: a folder's files are gathered from all of them.
        let mut dirs: Vec<String> = Vec::new();
        let mut by_dir: HashMap<String, Vec<Entry>> = HashMap::new();
        for e in entries {
            if !by_dir.contains_key(&e.dir) {
                dirs.push(e.dir.clone());
            }
            by_dir.entry(e.dir.clone()).or_default().push(e);
        }
        let mut out: Vec<Asset> = Vec::new();
        let mut seen: HashMap<(String, u64), usize> = HashMap::new();
        let (mut unmatched, mut unclear) = (0usize, 0usize);
        for dir in dirs {
            if TRASH.iter().any(|t| t.eq_ignore_ascii_case(&dir)) {
                continue;
            }
            let files = &by_dir[&dir];
            let (jsons, media): (Vec<&Entry>, Vec<&Entry>) = files.iter().partition(|e| e.text.is_some());
            let mut album: Option<String> = None;
            let mut photo_jsons: Vec<(Json, Meta)> = Vec::new();
            for j in jsons {
                match read_json(j.text.as_deref().unwrap_or_default()) {
                    Ok(Some(m)) => photo_jsons.push((Json { name: j.name.clone(), title: m.title.clone() }, m)),
                    Ok(None) => {
                        let v: Value = serde_json::from_str(j.text.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
                        album = Some(v.get("title").and_then(Value::as_str).filter(|t| !t.trim().is_empty()).map(str::to_string).unwrap_or_else(|| dir.clone()));
                    }
                    Err(_) => {}
                }
            }
            let names: Vec<String> = media.iter().map(|m| m.name.clone()).collect();
            let list: Vec<Json> = photo_jsons.iter().map(|(j, _)| j.clone()).collect();
            let outcomes = takeout_match::match_folder(&names, &list);
            for (m, outcome) in media.iter().zip(outcomes) {
                let Some(kind) = self.types.kind(&asset::extension(&m.name)) else { continue };
                let meta = match &outcome {
                    Outcome::Matched { json, trust, .. } => {
                        let mut meta = photo_jsons[*json].1.clone();
                        if *trust == Trust::Loose {
                            // A loose match gives the date only: the JSON may describe another moment.
                            meta = Meta { taken: meta.taken, trashed: meta.trashed, archived: meta.archived, ..Meta::default() };
                        }
                        Some(meta)
                    }
                    Outcome::Ambiguous => {
                        unclear += 1;
                        None
                    }
                    Outcome::NoMatch => {
                        unmatched += 1;
                        None
                    }
                };
                if meta.as_ref().is_some_and(|m| m.trashed) {
                    continue;
                }
                let key = (fold(&m.name), m.size);
                if let Some(&k) = seen.get(&key) {
                    // The same photo in a year folder and an album folder: one asset, with the album added.
                    if let Some(a) = &album {
                        if !out[k].albums.contains(a) {
                            out[k].albums.push(a.clone());
                        }
                    }
                    if let Some(meta) = &meta {
                        apply(&mut out[k], meta);
                    }
                    continue;
                }
                // An unpacked Takeout's files show their own date; archive entries keep the JSON's.
                let inside_date = match &m.at {
                    At::File(p) => crate::media_date::read(p),
                    _ => None,
                };
                let origin = match &m.at {
                    At::File(p) => Origin::File(p.clone()),
                    At::Zip(a, e) | At::Tar(a, e) => Origin::Archive(a.clone(), e.clone()),
                };
                let mut a = Asset {
                    origin,
                    filename: m.name.clone(),
                    relative: format!("{dir}/{}", m.name),
                    kind,
                    size: m.size,
                    modified: m.modified,
                    taken: None,
                    location: None,
                    description: None,
                    favorite: false,
                    albums: album.iter().cloned().collect(),
                    sidecar: None,
                    live_video: None,
                    is_live_video: false,
                    inside_date,
                    duration_ms: None,
                    archived: false,
                };
                if let Some(meta) = &meta {
                    apply(&mut a, meta);
                }
                seen.insert(key, out.len());
                out.push(a);
            }
        }
        crate::folder::pair_live_photos(&mut out);
        let mut notes = Vec::new();
        let missing = unmatched + unclear;
        if missing > 0 {
            notes.push(format!(
                "{missing} file{} {} no metadata match; {} listed under Waiting with {} file dates.",
                if missing == 1 { "" } else { "s" },
                if missing == 1 { "has" } else { "have" },
                if missing == 1 { "it is" } else { "they are" },
                if missing == 1 { "its" } else { "their" }
            ));
        }
        *self.notes.lock().unwrap() = notes;
        *self.reading.lock().unwrap() = None;
        Ok(out)
    }

    fn sha1(&self, asset: &Asset, state: &Mutex<State>) -> Option<String> {
        match &asset.origin {
            Origin::File(p) => state.lock().unwrap().sha1(p).ok(),
            Origin::Archive(archive, entry) => {
                if let Some(s) = self.tar_sums.lock().unwrap().get(&(archive.clone(), entry.clone())) {
                    return Some(s.clone());
                }
                // A zip entry: remembered by the archive's size and modified time, else read once.
                let meta = std::fs::metadata(archive).ok()?;
                let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
                let key = format!("zip:{}!{entry}", archive.display());
                if let Some(s) = state.lock().unwrap().known_sha1(&key, meta.len(), modified) {
                    return Some(s);
                }
                let f = std::fs::File::open(archive).ok()?;
                let mut zip = zip::ZipArchive::new(BufReader::new(f)).ok()?;
                let sum = sha1_of(&mut zip.by_name(entry).ok()?).ok()?;
                state.lock().unwrap().remember_sha1(&key, meta.len(), modified, &sum);
                Some(sum)
            }
            Origin::Immich(_) | Origin::Photos(..) => None,
        }
    }

    fn fetch(&self, asset: &Asset, scratch: &Path, progress: &Arc<AtomicU64>) -> Result<PathBuf, String> {
        match &asset.origin {
            Origin::File(p) => Ok(p.clone()),
            Origin::Archive(archive, entry) => {
                let to = scratch.join(crate::asset::leaf_name(&asset.filename));
                let lower = archive.to_string_lossy().to_lowercase();
                if lower.ends_with(".zip") {
                    let f = std::fs::File::open(archive).map_err(|e| format!("Can't read {}: {e}", archive.display()))?;
                    let mut zip = zip::ZipArchive::new(BufReader::new(f)).map_err(|e| e.to_string())?;
                    let mut e = zip.by_name(entry).map_err(|e| e.to_string())?;
                    copy_out(&mut e, &to, progress)?;
                } else {
                    self.fetch_tar(archive, entry, &to, progress)?;
                }
                Ok(to)
            }
            Origin::Immich(_) | Origin::Photos(..) => Err("Not a Takeout file.".into()),
        }
    }
}

/// Fills in what the asset doesn't know yet from a JSON file (each copy of a photo may know a little more).
fn apply(a: &mut Asset, m: &Meta) {
    a.taken = a.taken.or(m.taken);
    a.location = a.location.or(m.location);
    a.description = a.description.take().or(m.description.clone());
    a.favorite |= m.favorite;
    a.archived |= m.archived;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn photo_json(title: &str, secs: i64, extra: &str) -> String {
        format!(r#"{{"title":"{title}","description":"","photoTakenTime":{{"timestamp":"{secs}"}},"geoData":{{"latitude":0.0,"longitude":0.0}}{extra}}}"#)
    }

    /// A small Takeout: a year folder, an album holding one of the same photos, a Live Photo, a trashed photo,
    /// and one photo with no JSON.
    fn files() -> Vec<(String, Vec<u8>)> {
        let jpg = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.jpg")).unwrap();
        let mut other = jpg.clone();
        other.extend_from_slice(b"another photo");
        let y = "Takeout/Google Photos/Photos from 2019";
        let al = "Takeout/Google Photos/Beach 2019";
        vec![
            (format!("{y}/IMG_1.jpg"), jpg.clone()),
            (format!("{y}/IMG_1.jpg.supplemental-metadata.json"), photo_json("IMG_1.jpg", 1564827630, r#","geoDataExif":{"latitude":9.93,"longitude":-84.08},"favorited":true,"description":"Sunset""#).into_bytes()),
            (format!("{y}/IMG_2.HEIC"), other.clone()),
            (format!("{y}/IMG_2.MOV"), b"live video".to_vec()),
            (format!("{y}/IMG_2.HEIC.supplemental-metadata.json"), photo_json("IMG_2.HEIC", 1564827700, r#","geoDataExif":{"latitude":1.0,"longitude":2.0},"archived":true"#).into_bytes()),
            (format!("{y}/GONE.jpg"), b"trashed".to_vec()),
            (format!("{y}/GONE.jpg.json"), photo_json("GONE.jpg", 1564827800, r#","trashed":true"#).into_bytes()),
            (format!("{y}/NOJSON.jpg"), b"no json".to_vec()),
            (format!("{al}/IMG_1.jpg"), jpg),
            (format!("{al}/IMG_1.jpg.supplemental-metadata.json"), photo_json("IMG_1.jpg", 1564827630, "").into_bytes()),
            (format!("{al}/metadata.json"), br#"{"title":"Beach 2019","description":"","access":"protected"}"#.to_vec()),
        ]
    }

    fn check(list: &[Asset], source: &TakeoutSource) {
        // Trashed left out; the album's copy of IMG_1 merged with the year folder's (either may stand for it).
        let names: Vec<&str> = list.iter().map(|a| a.filename.as_str()).collect();
        assert_eq!(names, ["IMG_1.jpg", "IMG_2.HEIC", "IMG_2.MOV", "NOJSON.jpg"]);
        let one = &list[0];
        assert_eq!(one.albums, ["Beach 2019"]);
        assert_eq!(one.taken.unwrap().timestamp(), 1564827630);
        assert!(one.favorite);
        assert_eq!(one.description.as_deref(), Some("Sunset"));
        assert_eq!(one.location.unwrap().latitude, 9.93, "geoDataExif first");
        assert!(list[1].archived);
        assert_eq!(list[1].live_video, Some(2), "Live Photo paired");
        assert_eq!(list[2].taken.unwrap().timestamp(), 1564827700, "the video takes the still's date");
        assert_eq!(list[2].location, None, "but not its place: a loose match");
        assert_eq!(list[3].taken, None);
        assert_eq!(source.notes(), vec!["1 file has no metadata match; it is listed under Waiting with its file dates.".to_string()]);
    }

    /// Sends every listed asset through `fetch` and checks the bytes came out whole.
    fn fetch_all(source: &TakeoutSource, list: &[Asset], scratch: &Path) {
        let want: HashMap<String, Vec<u8>> = files().into_iter().map(|(p, b)| (split_path(&p).1, b)).collect();
        let state = Mutex::new(State::load(&scratch.join("state.json")).unwrap());
        // Backwards too, so the .tgz reader has to start again.
        for a in list.iter().chain(list.iter().rev()) {
            let p = Arc::new(AtomicU64::new(0));
            let f = source.fetch(a, &scratch.join("w0"), &p).unwrap();
            assert_eq!(std::fs::read(&f).unwrap(), want[&a.filename], "{}", a.filename);
            assert_eq!(p.load(Ordering::Relaxed), a.size);
            assert_eq!(source.sha1(a, &state).unwrap(), crate::state::sha1_file(&f).unwrap());
            std::fs::remove_file(&f).unwrap();
        }
    }

    #[test]
    fn reads_an_unpacked_takeout_folder() {
        let d = tempfile::tempdir().unwrap();
        for (p, b) in files() {
            let path = d.path().join(&p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b).unwrap();
        }
        let s = TakeoutSource::new(vec![d.path().join("Takeout")], None);
        let list = s.list().unwrap();
        check(&list, &s);
    }

    #[test]
    fn reads_zip_archives_split_in_two_and_pulls_files_out_one_at_a_time() {
        let d = tempfile::tempdir().unwrap();
        let all = files();
        // Takeout splits with no regard for folders: a JSON can be in one part and its photo in the other.
        let (first, second) = all.split_at(5);
        let mut parts = Vec::new();
        for (n, chunk) in [first, second].iter().enumerate() {
            let path = d.path().join(format!("takeout-001-{n}.zip"));
            let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            for (p, b) in chunk.iter() {
                z.start_file(p.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
                z.write_all(b).unwrap();
            }
            z.finish().unwrap();
            parts.push(path);
        }
        let s = TakeoutSource::new(parts, None);
        let list = s.list().unwrap();
        check(&list, &s);
        assert!(matches!(&list[0].origin, Origin::Archive(..)));
        fetch_all(&s, &list, &d.path().join("scratch"));
    }

    #[test]
    fn reads_a_tgz_from_start_to_end_and_starts_again_when_asked_for_an_earlier_file() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("takeout-001.tgz");
        let gz = flate2::write::GzEncoder::new(std::fs::File::create(&path).unwrap(), flate2::Compression::fast());
        let mut t = tar::Builder::new(gz);
        for (p, b) in files() {
            let mut h = tar::Header::new_gnu();
            h.set_size(b.len() as u64);
            h.set_mode(0o644);
            h.set_mtime(1_600_000_000);
            h.set_cksum();
            t.append_data(&mut h, &p, b.as_slice()).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap();
        let s = TakeoutSource::new(vec![path], None);
        let list = s.list().unwrap();
        check(&list, &s);
        fetch_all(&s, &list, &d.path().join("scratch"));
    }

    #[test]
    fn json_files_are_read_with_their_quirks() {
        let m = read_json(&photo_json("a.jpg", 0, r#","creationTime":{"timestamp":"1600000000"}"#)).unwrap().unwrap();
        assert_eq!(m.taken.unwrap().timestamp(), 1600000000, "creationTime when photoTakenTime is 0");
        assert_eq!(m.location, None, "0,0 is no place");
        assert_eq!(read_json(r#"{"title":"Album","description":""}"#).unwrap(), None, "album metadata");
        assert!(read_json("{oops").is_err());
    }
}
