//! The list's hover previews: small pictures loaded on one background thread and kept as textures, so resting the
//! pointer on a row never waits. The newest request goes first; requests nobody looks at any more are dropped.

use gs_core::asset::Asset;
use gs_core::immich::Server;
use gs_core::thumb::{self, Picture};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};

/// How many pictures are kept (each at most 320×320 pixels, so a few tens of megabytes at most).
const KEEP: usize = 200;
/// How many waiting requests are kept; older ones are dropped (the pointer has moved on).
const WAITING: usize = 4;

/// What a row's preview shows right now.
#[derive(Clone)]
pub enum Preview {
    Loading,
    Ready(egui::TextureHandle),
    /// No picture can be had: the tile shows the kind's mark.
    None,
}

#[derive(Default)]
struct Shared {
    waiting: Mutex<VecDeque<(String, Asset, Option<Server>)>>,
    wake: Condvar,
    done: Mutex<Vec<(String, Option<Picture>)>>,
}

#[derive(Default)]
pub struct Thumbs {
    shared: Arc<Shared>,
    started: bool,
    kept: HashMap<String, Preview>,
    order: VecDeque<String>,
}

/// The asset's key: where it is read from, and its size and time, so a changed file gets a new picture.
fn key(asset: &Asset) -> String {
    format!("{:?}|{}|{}", asset.origin, asset.size, asset.modified.timestamp())
}

impl Thumbs {
    /// The asset's preview, asking for it the first time. `server`: the Immich server an Immich asset is on.
    pub fn get(&mut self, ctx: &egui::Context, asset: &Asset, server: Option<&Server>) -> Preview {
        self.collect(ctx);
        let k = key(asset);
        if let Some(p) = self.kept.get(&k) {
            return p.clone();
        }
        self.start(ctx);
        let mut dropped = Vec::new();
        {
            let mut waiting = self.shared.waiting.lock().unwrap();
            waiting.push_back((k.clone(), asset.clone(), server.cloned()));
            while waiting.len() > WAITING {
                dropped.extend(waiting.pop_front().map(|(old, ..)| old));
            }
        }
        for old in dropped {
            // Asked again when the pointer comes back.
            self.kept.remove(&old);
            self.order.retain(|o| *o != old);
        }
        self.shared.wake.notify_one();
        self.keep(k, Preview::Loading);
        Preview::Loading
    }

    /// True when no picture is still loading (for the tests).
    pub fn settled(&mut self, ctx: &egui::Context) -> bool {
        self.collect(ctx);
        !self.kept.values().any(|p| matches!(p, Preview::Loading))
    }

    fn keep(&mut self, k: String, p: Preview) {
        if self.kept.insert(k.clone(), p).is_none() {
            self.order.push_back(k);
        }
        while self.order.len() > KEEP {
            if let Some(old) = self.order.pop_front() {
                self.kept.remove(&old);
            }
        }
    }

    /// Turns finished pictures into textures.
    fn collect(&mut self, ctx: &egui::Context) {
        let done = std::mem::take(&mut *self.shared.done.lock().unwrap());
        for (k, picture) in done {
            if !self.kept.contains_key(&k) {
                continue; // dropped while it loaded
            }
            let p = match picture {
                Some(p) => {
                    let size = [p.width as usize, p.height as usize];
                    let image = if p.premultiplied { egui::ColorImage::from_rgba_premultiplied(size, &p.rgba) } else { egui::ColorImage::from_rgba_unmultiplied(size, &p.rgba) };
                    Preview::Ready(ctx.load_texture(format!("thumb {k}"), image, egui::TextureOptions::LINEAR))
                }
                None => Preview::None,
            };
            self.kept.insert(k, p);
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        if self.started {
            return;
        }
        self.started = true;
        let shared = self.shared.clone();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("thumbnails".into()).spawn(move || loop {
            let (k, asset, server) = {
                let mut waiting = shared.waiting.lock().unwrap();
                loop {
                    // The newest first: it is the row under the pointer.
                    if let Some(job) = waiting.pop_back() {
                        break job;
                    }
                    waiting = shared.wake.wait(waiting).unwrap();
                }
            };
            let picture = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| thumb::picture(&asset, server.as_ref()))).ok().flatten();
            shared.done.lock().unwrap().push((k, picture));
            ctx.request_repaint();
        });
    }
}
