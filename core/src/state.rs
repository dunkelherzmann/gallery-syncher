//! What the app remembers between runs: each file's SHA-1 (so unchanged files aren't hashed again) and what went to
//! which destination. An unreadable file is an error, never "nothing done yet" (SPECIFICATION section 6).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Hashed {
    size: u64,
    modified: i64,
    sha1: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    /// File path → its last known size, modified time and SHA-1.
    hashes: BTreeMap<String, Hashed>,
    /// Destination key (server URL, folder path…) → SHA-1 → the id or path it has there.
    sent: BTreeMap<String, BTreeMap<String, String>>,
    /// Server key → names of automatic albums the user turned down (not offered again).
    #[serde(default)]
    declined: BTreeMap<String, std::collections::BTreeSet<String>>,
}

/// The state file, loaded once and saved after changes.
#[derive(Debug)]
pub struct State {
    path: PathBuf,
    data: Data,
    dirty: bool,
}

impl State {
    /// Loads the state file, or starts empty when there is none yet.
    pub fn load(path: &Path) -> Result<State, String> {
        let data = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| {
                format!("The app's record of past transfers ({}) can't be read: {e}. It was left as it is.", path.display())
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Data::default(),
            Err(e) => return Err(format!("Can't read {}: {e}", path.display())),
        };
        Ok(State { path: path.to_path_buf(), data, dirty: false })
    }

    /// Writes the state file if anything changed (to a temporary file first, then renamed over it).
    pub fn save(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.data).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())?;
        self.dirty = false;
        Ok(())
    }

    /// The file's SHA-1 (hex), from memory when its size and modified time haven't changed.
    pub fn sha1(&mut self, file: &Path) -> Result<String, String> {
        let meta = std::fs::metadata(file).map_err(|e| format!("Can't read {}: {e}", file.display()))?;
        let modified = meta.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
        let key = file.to_string_lossy().to_string();
        if let Some(h) = self.data.hashes.get(&key) {
            if h.size == meta.len() && h.modified == modified {
                return Ok(h.sha1.clone());
            }
        }
        let sha1 = sha1_file(file)?;
        self.data.hashes.insert(key, Hashed { size: meta.len(), modified, sha1: sha1.clone() });
        self.dirty = true;
        Ok(sha1)
    }

    /// A SHA-1 remembered for something that isn't a plain file (a file inside an archive), by a key of its own,
    /// while its size and modified time are unchanged.
    pub fn known_sha1(&self, key: &str, size: u64, modified: i64) -> Option<String> {
        self.data.hashes.get(key).filter(|h| h.size == size && h.modified == modified).map(|h| h.sha1.clone())
    }

    pub fn remember_sha1(&mut self, key: &str, size: u64, modified: i64, sha1: &str) {
        self.data.hashes.insert(key.to_string(), Hashed { size, modified, sha1: sha1.to_string() });
        self.dirty = true;
    }

    /// An automatic album the user turned down on this server: not offered again.
    pub fn decline(&mut self, server: &str, name: &str) {
        self.data.declined.entry(server.to_string()).or_default().insert(name.to_string());
        self.dirty = true;
    }

    pub fn declined(&self, server: &str, name: &str) -> bool {
        self.data.declined.get(server).is_some_and(|s| s.contains(name))
    }

    /// Where this SHA-1 went at this destination, if it was sent before.
    pub fn sent(&self, destination: &str, sha1: &str) -> Option<&str> {
        self.data.sent.get(destination).and_then(|m| m.get(sha1)).map(String::as_str)
    }

    /// How many files have a remembered hash, and how many were sent to each destination.
    pub fn counts(&self) -> (usize, BTreeMap<String, usize>) {
        (self.data.hashes.len(), self.data.sent.iter().map(|(k, v)| (k.clone(), v.len())).collect())
    }

    pub fn record_sent(&mut self, destination: &str, sha1: &str, id: &str) {
        self.data.sent.entry(destination.to_string()).or_default().insert(sha1.to_string(), id.to_string());
        self.dirty = true;
    }
}

/// SHA-1 of a file, read in a stream, as lower-case hex.
pub fn sha1_file(file: &Path) -> Result<String, String> {
    use sha1::{Digest, Sha1};
    let mut f = std::fs::File::open(file).map_err(|e| format!("Can't read {}: {e}", file.display()))?;
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("Can't read {}: {e}", file.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Immich keeps checksums in base64; this gives the hex form used everywhere else.
pub fn base64_to_hex(b64: &str) -> Option<String> {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = String::new();
    for c in b64.bytes().filter(|&c| c != b'=') {
        let v = A.iter().position(|&a| a == c)? as u32;
        bits = (bits << 6) | v;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push_str(&format!("{:02x}", (bits >> n) & 0xff));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_remembered_until_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.jpg");
        std::fs::write(&f, b"abc").unwrap();
        let state_file = dir.path().join("state.json");
        let mut s = State::load(&state_file).unwrap();
        assert_eq!(s.sha1(&f).unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
        s.record_sent("server", "a9993e364706816aba3e25717850c26c9cd0d89d", "id1");
        s.save().unwrap();
        let mut again = State::load(&state_file).unwrap();
        assert_eq!(again.sent("server", "a9993e364706816aba3e25717850c26c9cd0d89d"), Some("id1"));
        std::fs::write(&f, b"abcd").unwrap();
        assert_eq!(again.sha1(&f).unwrap(), "81fe8bfe87576c3ecb22426f8e57847382917acf");
    }

    #[test]
    fn a_damaged_state_file_is_an_error_not_a_fresh_start() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("state.json");
        std::fs::write(&p, b"{not json").unwrap();
        assert!(State::load(&p).unwrap_err().contains("can't be read"));
        assert_eq!(std::fs::read(&p).unwrap(), b"{not json");
    }

    #[test]
    fn base64_checksums_become_hex() {
        assert_eq!(base64_to_hex("qZk+NkcGgWq6PiVxeFDCbJzQ2J0=").unwrap(), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }
}
