//! The transfer engine: any source into any destination, three files at a time, with pause, cancel and retries
//! (SPECIFICATION sections 2 and 3).

use crate::asset::Asset;
use crate::state::State;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Where a file stands. The window's filter has one segment per variant group.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Waiting,
    /// Working on it: what is happening (`Hashing`, `Downloading`, `Uploading`, `Importing`) and how far, 0–1.
    Active(String, f32),
    Done,
    AlreadyThere,
    Failed(String),
}

/// One row of the transfer list.
#[derive(Clone, Debug)]
pub struct Item {
    pub asset: Asset,
    pub selected: bool,
    pub status: Status,
    /// SHA-1 (hex) when known: from the source, or after hashing.
    pub sha1: Option<String>,
    /// What the destination calls it once sent (an Immich id, a path…).
    pub sent_as: Option<String>,
}

/// A source: where assets come from.
pub trait Source: Send + Sync {
    /// Shown in messages: "the folder ~/Pictures", "Immich (Home server)".
    fn describe(&self) -> String;
    /// Finds the assets. Live Photo pairs are linked by `live_video`.
    fn list(&self) -> Result<Vec<Asset>, String>;
    /// What the window's notice line should say about this source after listing (files it couldn't match…).
    fn notes(&self) -> Vec<String> {
        Vec::new()
    }
    /// While listing: what is being read (shown at the footer's left), the step (at its right) and how far, 0–1.
    fn progress(&self) -> Option<(String, String, f32)> {
        None
    }
    /// The SHA-1 when the source can tell it cheaply (a file to hash, a server that knows it).
    fn sha1(&self, asset: &Asset, state: &Mutex<State>) -> Option<String>;
    /// A local file with the asset's bytes: the file itself, or a copy fetched into `scratch`.
    fn fetch(&self, asset: &Asset, scratch: &Path, progress: &Arc<AtomicU64>) -> Result<PathBuf, String>;
}

/// What a destination made of one file: its name for it, and whether it already had it (Immich answers
/// "duplicate" for a file it holds, which is the only check a source that can't hash first, like iCloud Photos, gets).
#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub id: String,
    pub already_there: bool,
}

impl Sent {
    /// A file the destination took as new.
    pub fn new(id: impl Into<String>) -> Sent {
        Sent { id: id.into(), already_there: false }
    }
}

/// A destination: where assets go.
pub trait Destination: Send + Sync {
    fn describe(&self) -> String;
    /// A stable key for the state file (a server URL, a folder path).
    fn key(&self) -> String;
    /// What this destination will drop from these assets, as sentences for the notice line.
    fn drops(&self, _assets: &[Asset]) -> Vec<String> {
        Vec::new()
    }
    /// Marks the items it already has as `AlreadyThere` (setting `sent_as`).
    fn check(&self, items: &mut [Item]) -> Result<(), String>;
    /// Sends one asset whose bytes are in `file`. `live_video` is what its Live Photo video was sent as.
    fn put(&self, asset: &Asset, file: &Path, live_video: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String>;
    /// After everything: albums and anything else done once.
    fn finish(&self, _items: &[Item]) -> Result<(), String> {
        Ok(())
    }
}

/// A running or finished transfer, shared with the window.
pub struct Job {
    pub items: Mutex<Vec<Item>>,
    pub paused: AtomicBool,
    pub cancelled: AtomicBool,
    /// Bytes moved so far, for speed and time left.
    pub bytes: AtomicU64,
    pub running: AtomicBool,
    /// A problem that stopped the whole job (not one file).
    pub error: Mutex<Option<String>>,
}

impl Job {
    pub fn new(items: Vec<Item>) -> Arc<Job> {
        Arc::new(Job {
            items: Mutex::new(items),
            paused: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            bytes: AtomicU64::new(0),
            running: AtomicBool::new(false),
            error: Mutex::new(None),
        })
    }

    /// Counts per status group: waiting, active, done, already there, failed.
    pub fn counts(&self) -> [usize; 5] {
        let mut c = [0; 5];
        for i in self.items.lock().unwrap().iter() {
            c[match i.status {
                Status::Waiting => 0,
                Status::Active(..) => 1,
                Status::Done => 2,
                Status::AlreadyThere => 3,
                Status::Failed(_) => 4,
            }] += 1;
        }
        c
    }

    fn set(&self, i: usize, s: Status) {
        self.items.lock().unwrap()[i].status = s;
    }
}

/// Lists the source and makes the rows (all selected, all waiting).
pub fn plan(source: &dyn Source) -> Result<Vec<Item>, String> {
    Ok(source
        .list()?
        .into_iter()
        .map(|asset| Item { asset, selected: true, status: Status::Waiting, sha1: None, sent_as: None })
        .collect())
}

/// Hashes what the source can, then asks the destination what it already has.
pub fn check(job: &Job, source: &dyn Source, dest: &dyn Destination, state: &Mutex<State>) -> Result<(), String> {
    let n = job.items.lock().unwrap().len();
    for i in 0..n {
        if job.cancelled.load(Ordering::Relaxed) {
            return Ok(());
        }
        let asset = job.items.lock().unwrap()[i].asset.clone();
        job.set(i, Status::Active("Hashing".into(), 0.0));
        let sum = source.sha1(&asset, state);
        let mut items = job.items.lock().unwrap();
        items[i].sha1 = sum.clone();
        items[i].status = Status::Waiting;
        if let Some(s) = &sum {
            if let Some(id) = state.lock().unwrap().sent(&dest.key(), s) {
                items[i].sent_as = Some(id.to_string());
            }
        }
    }
    let mut items = job.items.lock().unwrap().clone();
    dest.check(&mut items)?;
    let mut shared = job.items.lock().unwrap();
    for (row, checked) in shared.iter_mut().zip(items) {
        if checked.status == Status::AlreadyThere {
            row.status = Status::AlreadyThere;
            row.sent_as = checked.sent_as;
        }
    }
    Ok(())
}

/// Units of work: a still and its Live Photo video go together, video first.
fn units(items: &[Item]) -> Vec<Vec<usize>> {
    let partners: std::collections::HashSet<usize> = items.iter().filter_map(|i| i.asset.live_video).collect();
    let mut out = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if partners.contains(&i) {
            continue;
        }
        match item.asset.live_video {
            Some(v) => out.push(vec![v, i]),
            None => out.push(vec![i]),
        }
    }
    out
}

/// Sends every selected, waiting (or failed) item: three units at a time, each tried three times.
pub fn run(job: Arc<Job>, source: Arc<dyn Source>, dest: Arc<dyn Destination>, state: Arc<Mutex<State>>, scratch: PathBuf) {
    job.running.store(true, Ordering::Relaxed);
    let todo: Vec<Vec<usize>> = {
        let items = job.items.lock().unwrap();
        units(&items)
            .into_iter()
            .filter(|u| {
                u.iter().any(|&i| items[i].selected && matches!(items[i].status, Status::Waiting | Status::Failed(_)))
            })
            .collect()
    };
    let queue = Arc::new(Mutex::new(todo.into_iter()));
    let workers: Vec<_> = (0..3)
        .map(|w| {
            let (job, source, dest, state, queue) = (job.clone(), source.clone(), dest.clone(), state.clone(), queue.clone());
            let scratch = scratch.join(format!("w{w}"));
            std::thread::spawn(move || loop {
                while job.paused.load(Ordering::Relaxed) && !job.cancelled.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(200));
                }
                if job.cancelled.load(Ordering::Relaxed) {
                    return;
                }
                let Some(unit) = queue.lock().unwrap().next() else { return };
                let mut video_as: Option<String> = None;
                for (k, &i) in unit.iter().enumerate() {
                    let is_still_of_pair = unit.len() == 2 && k == 1;
                    let done = send_one(&job, &*source, &*dest, &state, &scratch, i, if is_still_of_pair { video_as.as_deref() } else { None });
                    if unit.len() == 2 && k == 0 {
                        video_as = done;
                    }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let items = job.items.lock().unwrap().clone();
    if !job.cancelled.load(Ordering::Relaxed) {
        if let Err(e) = dest.finish(&items) {
            *job.error.lock().unwrap() = Some(e);
        }
    }
    let _ = state.lock().unwrap().save();
    let _ = std::fs::remove_dir_all(&scratch);
    job.running.store(false, Ordering::Relaxed);
}

/// One file: fetch, send, retry twice with growing waits. Returns what the destination calls it.
fn send_one(
    job: &Job,
    source: &dyn Source,
    dest: &dyn Destination,
    state: &Mutex<State>,
    scratch: &Path,
    i: usize,
    live_video: Option<&str>,
) -> Option<String> {
    let (asset, status, sent_as, sha1) = {
        let items = job.items.lock().unwrap();
        let it = &items[i];
        (it.asset.clone(), it.status.clone(), it.sent_as.clone(), it.sha1.clone())
    };
    if status == Status::AlreadyThere || status == Status::Done {
        return sent_as;
    }
    let mut last = String::new();
    for attempt in 0..3 {
        if job.cancelled.load(Ordering::Relaxed) {
            job.set(i, Status::Waiting);
            return None;
        }
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2u64.pow(attempt)));
        }
        let progress = Arc::new(AtomicU64::new(0));
        let size = asset.size.max(1);
        let result = (|| {
            let fetching = !matches!(asset.origin, crate::asset::Origin::File(_));
            if fetching {
                job.set(i, Status::Active("Downloading".into(), 0.0));
            }
            let file = watch(job, i, &progress, size, if fetching { "Downloading" } else { "Uploading" }, || {
                source.fetch(&asset, scratch, &progress)
            })?;
            progress.store(0, Ordering::Relaxed);
            let r = watch(job, i, &progress, size, "Uploading", || dest.put(&asset, &file, live_video, &progress));
            if fetching {
                let _ = std::fs::remove_file(&file);
            }
            r
        })();
        match result {
            Ok(Sent { id, already_there }) => {
                if let Some(s) = &sha1 {
                    state.lock().unwrap().record_sent(&dest.key(), s, &id);
                }
                let mut items = job.items.lock().unwrap();
                items[i].status = if already_there { Status::AlreadyThere } else { Status::Done };
                items[i].sent_as = Some(id.clone());
                return Some(id);
            }
            Err(e) => last = e,
        }
    }
    job.set(i, Status::Failed(format!("Failed after 3 tries. {last}")));
    None
}

/// Runs `f` while a thread copies byte progress into the row's status and the job's byte count.
fn watch<T>(job: &Job, i: usize, progress: &Arc<AtomicU64>, size: u64, what: &str, f: impl FnOnce() -> T) -> T {
    let stop = Arc::new(AtomicBool::new(false));
    let r = std::thread::scope(|s| {
        let stop2 = stop.clone();
        s.spawn(move || {
            let mut seen = 0u64;
            while !stop2.load(Ordering::Relaxed) {
                let now = progress.load(Ordering::Relaxed);
                job.bytes.fetch_add(now.saturating_sub(seen), Ordering::Relaxed);
                seen = now;
                job.set(i, Status::Active(what.into(), (now as f32 / size as f32).min(1.0)));
                std::thread::sleep(Duration::from_millis(150));
            }
            let now = progress.load(Ordering::Relaxed);
            job.bytes.fetch_add(now.saturating_sub(seen), Ordering::Relaxed);
        });
        let r = f();
        stop.store(true, Ordering::Relaxed);
        r
    });
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::{Kind, Origin};
    use chrono::Utc;

    fn item(name: &str, live_video: Option<usize>) -> Item {
        Item {
            asset: Asset {
                origin: Origin::File(name.into()),
                filename: name.into(),
                relative: name.into(),
                kind: Kind::Photo,
                size: 1,
                modified: Utc::now(),
                taken: None,
                location: None,
                description: None,
                favorite: false,
                albums: vec![],
                sidecar: None,
                live_video,
                is_live_video: false,
                inside_date: None,
                duration_ms: None,
                archived: false,
            },
            selected: true,
            status: Status::Waiting,
            sha1: None,
            sent_as: None,
        }
    }

    #[test]
    fn live_pairs_travel_together_video_first() {
        let items = vec![item("a.heic", Some(1)), item("a.mov", None), item("b.jpg", None)];
        assert_eq!(units(&items), vec![vec![1, 0], vec![2]]);
    }
}
