//! Immich as a source (albums or everything, with metadata from the API) and as a destination (the mobile apps'
//! upload, albums by name).

use crate::asset::{Asset, Kind, Origin};
use crate::immich::{RemoteAsset, Server};
use crate::state::{base64_to_hex, State};
use crate::transfer::{Destination, Item, Sent, Source, Status};
use crate::xmp;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

pub struct ImmichSource {
    pub server: Server,
    /// Album ids; empty means everything.
    pub albums: Vec<String>,
    /// Asset id → SHA-1 (hex), filled while listing.
    pub checksums: Mutex<HashMap<String, String>>,
}

impl ImmichSource {
    pub fn new(server: Server, albums: Vec<String>) -> ImmichSource {
        ImmichSource { server, albums, checksums: Mutex::new(HashMap::new()) }
    }
}

impl Source for ImmichSource {
    fn describe(&self) -> String {
        "Immich".into()
    }

    fn list(&self) -> Result<Vec<Asset>, String> {
        let names: HashMap<String, String> = self.server.albums()?.into_iter().map(|a| (a.id, a.name)).collect();
        let mut by_id: BTreeMap<String, (RemoteAsset, Vec<String>)> = BTreeMap::new();
        let mut order = Vec::new();
        if self.albums.is_empty() {
            for r in self.server.assets(None)? {
                order.push(r.id.clone());
                by_id.insert(r.id.clone(), (r, vec![]));
            }
            for (id, name) in &names {
                for r in self.server.assets(Some(id))? {
                    if let Some(e) = by_id.get_mut(&r.id) {
                        e.1.push(name.clone());
                    }
                }
            }
        } else {
            for album in &self.albums {
                let name = names.get(album).cloned().unwrap_or_default();
                for r in self.server.assets(Some(album))? {
                    let e = by_id.entry(r.id.clone()).or_insert_with(|| {
                        order.push(r.id.clone());
                        (r.clone(), vec![])
                    });
                    e.1.push(name.clone());
                }
            }
        }
        // Hidden Live Photo videos don't show in searches of the timeline; fetch them by the still's link.
        let mut out: Vec<Asset> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for id in &order {
            let (r, albums) = &by_id[id];
            if let Some(h) = remote_sha1(r) {
                self.checksums.lock().unwrap().insert(r.id.clone(), h);
            }
            let mut a = r.to_asset();
            a.albums = albums.clone();
            index.insert(r.id.clone(), out.len());
            out.push(a);
        }
        for i in 0..out.len() {
            let Origin::Immich(id) = &out[i].origin else { continue };
            let Some(video) = by_id.get(id).and_then(|(r, _)| r.live_video_id.clone()) else { continue };
            let v = match index.get(&video) {
                Some(&v) => v,
                None => {
                    let still = &out[i];
                    let stem = crate::asset::stem(&still.filename).to_string();
                    out.push(Asset {
                        origin: Origin::Immich(video.clone()),
                        filename: format!("{stem}.MOV"),
                        relative: format!("{stem}.MOV"),
                        kind: Kind::Video,
                        size: 0,
                        modified: still.modified,
                        taken: still.taken,
                        location: still.location,
                        description: None,
                        favorite: false,
                        albums: still.albums.clone(),
                        sidecar: None,
                        live_video: None,
                        is_live_video: true,
                        inside_date: None,
                        duration_ms: None,
                        archived: false,
                    });
                    index.insert(video.clone(), out.len() - 1);
                    out.len() - 1
                }
            };
            out[v].is_live_video = true;
            out[i].live_video = Some(v);
        }
        Ok(out)
    }

    fn sha1(&self, asset: &Asset, _state: &Mutex<State>) -> Option<String> {
        match &asset.origin {
            Origin::Immich(id) => self.checksums.lock().unwrap().get(id).cloned(),
            _ => None,
        }
    }

    fn fetch(&self, asset: &Asset, scratch: &Path, progress: &Arc<AtomicU64>) -> Result<PathBuf, String> {
        let Origin::Immich(id) = &asset.origin else { return Err("Not an Immich asset.".into()) };
        std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
        let path = scratch.join(crate::asset::leaf_name(&asset.filename));
        let mut f = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        self.server.download(id, &mut f, Some(progress.clone()))?;
        Ok(path)
    }
}

pub struct ImmichDestination {
    pub server: Server,
    /// A folder for sidecars made on the fly.
    pub scratch: PathBuf,
}

impl Destination for ImmichDestination {
    fn describe(&self) -> String {
        "Immich".into()
    }

    fn key(&self) -> String {
        format!("immich:{}", self.server.api)
    }

    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        let ask: Vec<(String, String)> =
            items.iter().enumerate().filter_map(|(i, it)| it.sha1.clone().map(|s| (i.to_string(), s))).collect();
        for c in self.server.bulk_check(&ask)? {
            if let (Ok(i), Some(id)) = (c.id.parse::<usize>(), c.existing) {
                items[i].status = Status::AlreadyThere;
                items[i].sent_as = Some(id);
            }
        }
        Ok(())
    }

    fn put(&self, asset: &Asset, file: &Path, live_video: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        let mut a = asset.clone();
        let mut made = None;
        if a.sidecar.is_none() && (a.location.is_some() || a.description.is_some()) && !matches!(a.origin, Origin::Immich(_)) {
            std::fs::create_dir_all(&self.scratch).map_err(|e| e.to_string())?;
            let p = self.scratch.join(format!("{}-{}.xmp", crate::asset::leaf_name(&a.filename), std::process::id()));
            std::fs::write(&p, xmp::write(&a)).map_err(|e| e.to_string())?;
            a.sidecar = Some(p.clone());
            made = Some(p);
        }
        let r = self.server.upload(&a, file, live_video, Some(progress.clone()));
        if let Some(p) = made {
            let _ = std::fs::remove_file(p);
        }
        let up = r?;
        Ok(Sent { id: up.id, already_there: up.duplicate })
    }

    /// Puts what was sent into albums of the same names, making the ones that are missing.
    fn finish(&self, items: &[Item]) -> Result<(), String> {
        let mut wanted: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for it in items {
            if let (Some(id), Status::Done | Status::AlreadyThere) = (&it.sent_as, &it.status) {
                for album in &it.asset.albums {
                    wanted.entry(album.as_str()).or_default().push(id.clone());
                }
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let existing: HashMap<String, String> = self.server.albums()?.into_iter().map(|a| (a.name, a.id)).collect();
        for (name, ids) in wanted {
            let id = match existing.get(name) {
                Some(id) => id.clone(),
                None => self.server.create_album(name)?,
            };
            self.server.add_to_album(&id, &ids)?;
        }
        Ok(())
    }
}

/// The server's checksum for an asset it listed, in hex.
pub fn remote_sha1(r: &RemoteAsset) -> Option<String> {
    base64_to_hex(&r.checksum)
}
