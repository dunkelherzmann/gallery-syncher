//! The app's data folder: the vault of saved sign-ins (sealed behind the Administrator Password, never the
//! Keychain), the state file and a scratch folder (SPECIFICATION sections 1 and 6).

use crate::vault;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The shortest Administrator Password the app accepts when one is chosen.
pub const MIN_PASSWORD: usize = 8;

/// One saved Immich server. The password is never kept; the token is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedServer {
    pub name: String,
    pub url: String,
    pub email: String,
    pub token: String,
    #[serde(default)]
    pub trust_self_signed: bool,
    /// The SHA-256 of the self-signed certificate trusted at sign-in (immich.rs `Pinned`); only that one is trusted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cert_pin: Option<String>,
}

/// The Google account set up for uploads and Drive (spec 3.4, 3.5): the user's own OAuth client and its refresh token.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GoogleAccount {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    #[serde(default)]
    pub email: String,
    /// When Google ends this sign-in (Unix seconds), if it said so: a client in Testing gets 7 days
    /// (`refresh_token_expires_in` in the token answer). None: it lasts.
    #[serde(default)]
    pub ends_at: Option<i64>,
}

/// The user's own Google Cloud OAuth client (a "Desktop app" client), imported from the JSON file Google gives
/// (docs/google-cloud-setup.md). Kept apart from the account so it can be imported before signing in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: String,
    #[serde(default)]
    pub project_id: String,
}

/// What the vault holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Secrets {
    pub servers: Vec<SavedServer>,
    /// The name of the server in use.
    pub current: Option<String>,
    #[serde(default)]
    pub google: Option<GoogleAccount>,
    #[serde(default)]
    pub google_client: Option<GoogleClient>,
}

impl Secrets {
    pub fn current(&self) -> Option<&SavedServer> {
        let name = self.current.as_deref()?;
        self.servers.iter().find(|s| s.name == name)
    }

    /// Adds the server, or replaces the one with the same name, and makes it current.
    pub fn save_server(&mut self, s: SavedServer) {
        self.current = Some(s.name.clone());
        match self.servers.iter_mut().find(|o| o.name == s.name) {
            Some(o) => *o = s,
            None => self.servers.push(s),
        }
    }

    /// Imports a Google client. A different client forgets the sign-in: its token only works with the client that
    /// made it.
    pub fn set_google_client(&mut self, client: GoogleClient) {
        if self.google.as_ref().is_some_and(|g| g.client_id != client.client_id) {
            self.google = None;
        }
        self.google_client = Some(client);
    }

    /// Forgets a server (after signing out). The next one becomes current.
    pub fn remove_server(&mut self, name: &str) -> bool {
        let before = self.servers.len();
        self.servers.retain(|s| s.name != name);
        if self.current.as_deref() == Some(name) {
            self.current = self.servers.first().map(|s| s.name.clone());
        }
        self.servers.len() != before
    }
}

/// The data folder and the paths in it.
#[derive(Clone, Debug)]
pub struct DataDir {
    pub root: PathBuf,
}

impl DataDir {
    /// `GALLERY_SYNCHER_DATA` when set (tests use it), else the system's place for app data.
    pub fn default_location() -> DataDir {
        if let Some(d) = std::env::var_os("GALLERY_SYNCHER_DATA") {
            return DataDir { root: PathBuf::from(d) };
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let root = if cfg!(target_os = "macos") {
            home.join("Library/Application Support/Gallery Syncher")
        } else if cfg!(windows) {
            std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or(home).join("Gallery Syncher")
        } else {
            std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("gallery-syncher")
        };
        DataDir { root }
    }

    pub fn vault(&self) -> PathBuf {
        self.root.join("vault.bin")
    }
    pub fn state(&self) -> PathBuf {
        self.root.join("state.json")
    }
    pub fn scratch(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn has_vault(&self) -> bool {
        self.vault().is_file()
    }

    /// Opens the vault with the Administrator Password. No vault yet means empty secrets (the password given
    /// becomes the vault's when it is first saved).
    pub fn open(&self, password: &str) -> Result<Secrets, String> {
        match std::fs::read(self.vault()) {
            Ok(bytes) => {
                let plain = vault::open(password, &bytes).map_err(|_| "Wrong Administrator Password, or the vault is damaged.".to_string())?;
                serde_json::from_slice(&plain).map_err(|e| format!("The vault opened but can't be read: {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Secrets::default()),
            Err(e) => Err(format!("Can't read {}: {e}", self.vault().display())),
        }
    }

    /// Seals and writes the vault (to a temporary file first, then renamed over it).
    pub fn save(&self, password: &str, secrets: &Secrets) -> Result<(), String> {
        if password.is_empty() {
            return Err("The Administrator Password can't be empty.".into());
        }
        std::fs::create_dir_all(&self.root).map_err(|e| format!("Can't make {}: {e}", self.root.display()))?;
        private_dir(&self.root);
        let sealed = vault::seal(password, &serde_json::to_vec(secrets).map_err(|e| e.to_string())?)?;
        write_atomic(&self.vault(), &sealed)
    }

    /// Saves the window's servers while keeping the Google client and sign-in as they are on disk: the window
    /// holds the vault it unlocked earlier, and the command line may have signed in to Google since.
    pub fn save_keeping_google(&self, password: &str, secrets: &mut Secrets) -> Result<(), String> {
        if let Ok(disk) = self.open(password) {
            secrets.google = disk.google;
            secrets.google_client = disk.google_client;
        }
        self.save(password, secrets)
    }

    /// Changes the Google client or sign-in: reads the vault from disk first (the command line may have changed it),
    /// applies `change` to its Google fields only, keeps the servers as they are on disk, and saves. Returns what is
    /// now in the vault.
    pub fn save_google(&self, password: &str, change: impl FnOnce(&mut Secrets)) -> Result<Secrets, String> {
        let mut disk = self.open(password)?;
        let mut edited = disk.clone();
        change(&mut edited);
        disk.google = edited.google;
        disk.google_client = edited.google_client;
        self.save(password, &disk)?;
        Ok(disk)
    }

    /// Back Up App Data: the vault (still sealed) and the state file in one file.
    pub fn back_up(&self, to: &Path) -> Result<(), String> {
        let read = |p: PathBuf| std::fs::read(&p).ok().map(|b| b.iter().map(|x| format!("{x:02x}")).collect::<String>());
        let v = serde_json::json!({ "app": "Gallery Syncher", "backup": 1, "vault": read(self.vault()), "state": read(self.state()) });
        write_atomic(to, &serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?)
    }

    /// Restore App Data: puts back what `back_up` wrote, replacing the vault and state file.
    pub fn restore(&self, from: &Path) -> Result<(), String> {
        let bad = || format!("{} isn't a Gallery Syncher backup.", from.display());
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(from).map_err(|e| e.to_string())?).map_err(|_| bad())?;
        if v.get("app").and_then(|a| a.as_str()) != Some("Gallery Syncher") {
            return Err(bad());
        }
        let hex = |k: &str| -> Result<Option<Vec<u8>>, String> {
            match v.get(k).and_then(|x| x.as_str()) {
                None => Ok(None),
                Some(h) if h.len() % 2 == 0 => (0..h.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&h[i..i + 2], 16).map_err(|_| bad()))
                    .collect::<Result<Vec<u8>, String>>()
                    .map(Some),
                Some(_) => Err(bad()),
            }
        };
        let (vault_bytes, state_bytes) = (hex("vault")?, hex("state")?);
        std::fs::create_dir_all(&self.root).map_err(|e| e.to_string())?;
        private_dir(&self.root);
        if let Some(b) = vault_bytes {
            write_atomic(&self.vault(), &b)?;
        }
        if let Some(b) = state_bytes {
            write_atomic(&self.state(), &b)?;
        }
        Ok(())
    }
}

/// Writes to a temporary file, then renames it over `path`. On Linux and macOS the file is readable by its owner only
/// (the vault, the state and backups hold tokens and file names), whatever the folder allows.
/// The app's data folder is its owner's only (Linux's ~/.local/share is often readable by everyone).
fn private_dir(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = dir;
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, bytes));
    written.map_err(|e| format!("Can't write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Can't write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str) -> SavedServer {
        SavedServer { name: name.into(), url: format!("https://{name}"), email: "a@b.c".into(), token: format!("tok-{name}"), trust_self_signed: false, cert_pin: None }
    }

    #[test]
    fn saved_servers_live_sealed_behind_the_administrator_password() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().join("data") };
        assert_eq!(data.open("pw").unwrap(), Secrets::default());
        let mut s = Secrets::default();
        s.save_server(server("home"));
        s.save_server(server("work"));
        assert_eq!(s.current().unwrap().name, "work");
        data.save("pw", &s).unwrap();
        let raw = std::fs::read(data.vault()).unwrap();
        assert!(!raw.windows(8).any(|w| w == b"tok-home"), "token not in the clear");
        assert!(data.open("nope").unwrap_err().contains("Wrong Administrator Password"));
        let mut back = data.open("pw").unwrap();
        assert_eq!(back, s);
        back.save_server(SavedServer { token: "new".into(), ..server("home") });
        assert_eq!(back.servers.len(), 2);
        assert!(back.remove_server("home"));
        assert_eq!(back.current.as_deref(), Some("work"));
        assert!(back.remove_server("work"));
        assert_eq!(back.current, None);
        assert!(data.save("", &back).is_err());
    }

    #[test]
    fn a_window_save_keeps_a_google_sign_in_made_since() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().into() };
        let mut window = Secrets::default();
        data.save("pw-123456", &window).unwrap();
        let mut cli = data.open("pw-123456").unwrap();
        cli.google = Some(GoogleAccount { refresh_token: "rt".into(), ..Default::default() });
        data.save("pw-123456", &cli).unwrap();
        window.save_server(server("a"));
        data.save_keeping_google("pw-123456", &mut window).unwrap();
        let after = data.open("pw-123456").unwrap();
        assert_eq!(after.google.unwrap().refresh_token, "rt");
        assert_eq!(after.servers.len(), 1);
    }

    #[test]
    fn a_google_save_reads_the_vault_first_and_keeps_its_servers() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().into() };
        // The window unlocked an empty vault; the command line then saved a server.
        let window = Secrets::default();
        data.save("pw-123456", &window).unwrap();
        let mut cli = data.open("pw-123456").unwrap();
        cli.save_server(server("a"));
        data.save("pw-123456", &cli).unwrap();
        let client = GoogleClient { client_id: "one".into(), client_secret: "s".into(), project_id: "p".into() };
        let after = data.save_google("pw-123456", |s| s.set_google_client(client.clone())).unwrap();
        assert_eq!(after.servers.len(), 1, "the server saved since is kept");
        assert_eq!(data.open("pw-123456").unwrap(), after);
        // Signed in with that client; a different client forgets the sign-in, the same one keeps it.
        data.save_google("pw-123456", |s| s.google = Some(GoogleAccount { client_id: "one".into(), refresh_token: "rt".into(), ..Default::default() })).unwrap();
        let same = data.save_google("pw-123456", |s| s.set_google_client(client.clone())).unwrap();
        assert!(same.google.is_some());
        let other = data.save_google("pw-123456", |s| s.set_google_client(GoogleClient { client_id: "two".into(), ..client.clone() })).unwrap();
        assert!(other.google.is_none());
        assert_eq!(other.servers.len(), 1);
        // Only the Google fields change, whatever the closure does to the rest.
        let kept = data.save_google("pw-123456", |s| s.servers.clear()).unwrap();
        assert_eq!(kept.servers.len(), 1);
        assert!(data.save_google("wrong-pw", |_| {}).is_err());
    }

    #[test]
    fn back_up_and_restore_bring_back_the_vault_and_state() {
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().join("a") };
        let mut s = Secrets::default();
        s.save_server(server("home"));
        data.save("pw", &s).unwrap();
        std::fs::write(data.state(), b"{\"hashes\":{},\"sent\":{}}").unwrap();
        let file = d.path().join("backup.gsbackup");
        data.back_up(&file).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("tok-home"));
        let other = DataDir { root: d.path().join("b") };
        other.restore(&file).unwrap();
        assert_eq!(other.open("pw").unwrap(), s);
        assert_eq!(std::fs::read(other.state()).unwrap(), std::fs::read(data.state()).unwrap());
        std::fs::write(d.path().join("x"), b"{}").unwrap();
        assert!(other.restore(&d.path().join("x")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn the_vault_and_backups_are_readable_by_their_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let d = tempfile::tempdir().unwrap();
        let data = DataDir { root: d.path().join("data") };
        data.save("pw", &Secrets::default()).unwrap();
        let file = d.path().join("backup.gsbackup");
        data.back_up(&file).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&data.vault()), 0o600);
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&data.root), 0o700);
    }
}
