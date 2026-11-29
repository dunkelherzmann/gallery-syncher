//! Google: sign-in with the user's own Google Cloud OAuth client (SPECIFICATION 3.5; the app ships no client id),
//! Google Photos as a destination (the Library API's append-only upload), and Google Drive as the place Takeout
//! archives arrive (spec 3.4). Sign-in uses the system browser, PKCE and a loopback address on 127.0.0.1; the
//! refresh token goes into the app's vault.

use crate::asset::{Asset, Kind};
use crate::store::{GoogleAccount, GoogleClient};
use crate::transfer::{Destination, Item, Sent};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Upload to Google Photos, see the albums the app made, read Drive's files (Takeout archives), and write files of
/// its own into Drive (the Syncher folder).
pub const SCOPES: &str = "https://www.googleapis.com/auth/photoslibrary.appendonly https://www.googleapis.com/auth/photoslibrary.readonly.appcreateddata https://www.googleapis.com/auth/drive.readonly https://www.googleapis.com/auth/drive.file";

/// Reads the client file Google Cloud gives for an OAuth client (`client_secret_….json`). Only a "Desktop app"
/// client (`installed`) can sign in through the loopback address; other kinds are explained, not guessed at.
pub fn read_client(text: &str) -> Result<GoogleClient, String> {
    const NOT_A_CLIENT: &str = "This isn't a Google client file.";
    let v: Value = serde_json::from_str(text).map_err(|_| NOT_A_CLIENT.to_string())?;
    if v.get("type").and_then(Value::as_str) == Some("service_account") {
        return Err("This is a service account key, not a client. Import a Desktop app client (step 6 of the guide).".into());
    }
    let Some(c) = v.get("installed") else {
        return Err(if v.get("web").is_some() { "This is a \"Web application\" client. Import a Desktop app client (step 6 of the guide).".into() } else { NOT_A_CLIENT.into() });
    };
    let field = |k: &str| c.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).ok_or(format!("The client file has no {k}."));
    Ok(GoogleClient { client_id: field("client_id")?, client_secret: field("client_secret")?, project_id: c.get("project_id").and_then(Value::as_str).unwrap_or_default().into() })
}

/// Whether `url` is at `base` itself (same scheme, host and port), so a sign-in token can go with it.
fn under(url: &str, base: &str) -> bool {
    url.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || rest.starts_with('?'))
}

/// The addresses Google's services answer at; the tests point them at a stand-in.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub auth: String,
    pub token: String,
    /// Where a token is revoked (signing out).
    pub revoke: String,
    pub photos: String,
    pub drive: String,
}

impl Endpoints {
    /// Google's own addresses, or every service at `GALLERY_SYNCHER_GOOGLE_URL` (a local stand-in, for tests).
    pub fn from_env() -> Endpoints {
        match std::env::var("GALLERY_SYNCHER_GOOGLE_URL") {
            Ok(url) if !url.is_empty() => Endpoints { auth: format!("{url}/auth"), token: format!("{url}/token"), revoke: format!("{url}/revoke"), photos: url.clone(), drive: url },
            _ => Endpoints::default(),
        }
    }
}

impl Default for Endpoints {
    fn default() -> Self {
        Endpoints {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            photos: "https://photoslibrary.googleapis.com".into(),
            drive: "https://www.googleapis.com".into(),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(10)).timeout_read(Duration::from_secs(300)).build()
}

/// Said when the sign-in predates a permission the app now asks for (Google Drive's, for one).
pub const NEEDS_NEW_SIGN_IN: &str = "Google needs a new sign-in to allow this. Sign in to Google again.";

fn explain(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let msg = serde_json::from_str::<Value>(&body)
                .ok()
                .and_then(|v| v.pointer("/error/message").or_else(|| v.get("error_description")).or_else(|| v.get("error")).and_then(Value::as_str).map(String::from))
                .unwrap_or_else(|| body.chars().take(200).collect());
            if code == 403 && msg.to_lowercase().contains("insufficient authentication scopes") {
                return NEEDS_NEW_SIGN_IN.to_string();
            }
            format!("Google answered {code}: {msg}")
        }
        ureq::Error::Transport(t) => format!("Google didn't answer ({t})."),
    }
}

fn b64url(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn sha256(data: &[u8]) -> [u8; 32] {
    // Small and dependency-free: SHA-256 as FIPS 180-4 gives it, for the PKCE challenge only.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// A sign-in in progress: open `url` in the browser, then `finish` waits for Google to send the user back.
pub struct SignIn {
    pub url: String,
    listener: std::net::TcpListener,
    verifier: String,
    state: String,
    redirect: String,
}

impl SignIn {
    /// Starts listening on a free 127.0.0.1 port and builds Google's consent address.
    pub fn start(client_id: &str, endpoints: &Endpoints) -> Result<SignIn, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(|e| e.to_string())?.port());
        let mut r = [0u8; 48];
        getrandom::fill(&mut r).map_err(|e| e.to_string())?;
        let verifier = b64url(&r);
        let state = b64url(&r[..12]);
        let challenge = b64url(&sha256(verifier.as_bytes()));
        let url = format!(
            "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={challenge}&code_challenge_method=S256&state={state}&access_type=offline&prompt=consent",
            endpoints.auth,
            enc(client_id),
            enc(&redirect),
            enc(SCOPES)
        );
        Ok(SignIn { url, listener, verifier, state, redirect })
    }

    /// Waits (up to `wait`) for the browser to come back with the code, then trades it for tokens.
    pub fn finish(self, client_id: &str, client_secret: &str, endpoints: &Endpoints, wait: Duration) -> Result<GoogleAccount, String> {
        self.finish_until(client_id, client_secret, endpoints, wait, &AtomicBool::new(false))
    }

    /// `finish`, stopping with `CANCELLED` as soon as `cancel` is set (the window's Cancel).
    pub fn finish_until(self, client_id: &str, client_secret: &str, endpoints: &Endpoints, wait: Duration, cancel: &AtomicBool) -> Result<GoogleAccount, String> {
        self.listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let start = Instant::now();
        let mut stream = loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            match self.listener.accept() {
                Ok((s, _)) => break s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < wait => std::thread::sleep(Duration::from_millis(100)),
                Err(_) => return Err("The Google sign-in wasn't finished in the browser.".into()),
            }
        };
        stream.set_nonblocking(false).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        let request = String::from_utf8_lossy(&buf[..n]).to_string();
        let query = request.split_whitespace().nth(1).and_then(|p| p.split_once('?')).map(|(_, q)| q.to_string()).unwrap_or_default();
        let param = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(&format!("{k}="))).map(|v| v.replace("%2F", "/").replace("%2B", "+"));
        let reply = |s: &mut std::net::TcpStream, text: &str| {
            let body = format!("<!doctype html><meta charset=utf-8><title>Gallery Syncher</title><p style=\"font:16px -apple-system,sans-serif;margin:3em\">{text}</p>");
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        };
        if param("state").as_deref() != Some(&self.state) {
            reply(&mut stream, "This sign-in didn't come from Gallery Syncher. Nothing was saved.");
            return Err("The answer from Google didn't match this sign-in.".into());
        }
        let Some(code) = param("code") else {
            reply(&mut stream, "Google sign-in was cancelled. Nothing was saved.");
            return Err(match param("error").unwrap_or_default().as_str() {
                "access_denied" => "You declined access in the browser.".into(),
                e => format!("Google sign-in was cancelled ({e})."),
            });
        };
        let v: Value = agent()
            .post(&endpoints.token)
            .send_form(&[("code", &code), ("client_id", client_id), ("client_secret", client_secret), ("redirect_uri", &self.redirect), ("grant_type", "authorization_code"), ("code_verifier", &self.verifier)])
            .map_err(explain)?
            .into_json()
            .map_err(|e| e.to_string())?;
        let refresh = v.get("refresh_token").and_then(Value::as_str).ok_or("Google sent no lasting sign-in (refresh token).")?;
        // A client in Testing: Google says when the sign-in ends (7 days).
        let ends_at = v.get("refresh_token_expires_in").and_then(Value::as_i64).map(|s| chrono::Utc::now().timestamp() + s);
        reply(&mut stream, "Signed in. You can close this tab and go back to Gallery Syncher.");
        Ok(GoogleAccount { client_id: client_id.into(), client_secret: client_secret.into(), refresh_token: refresh.into(), email: String::new(), ends_at })
    }
}

/// What `SignIn::finish_until` returns when it was cancelled.
pub const CANCELLED: &str = "The Google sign-in was cancelled.";

/// What `Google::token` says when Google refuses the refresh token (it ended, or was revoked).
pub const ENDED: &str = "The Google sign-in has ended. Sign in again.";

/// Whether an error from Google means the sign-in has ended, so the user must sign in again.
pub fn is_ended(error: &str) -> bool {
    error == ENDED
}

/// Cancels the app's access at Google (signing out): the refresh token and every access token made from it stop
/// working. <https://developers.google.com/identity/protocols/oauth2/native-app#tokenrevoke>
pub fn revoke(token: &str, endpoints: &Endpoints) -> Result<(), String> {
    agent().post(&endpoints.revoke).send_form(&[("token", token)]).map_err(explain)?;
    Ok(())
}

/// A signed-in Google account: hands out access tokens, renewing them from the refresh token.
pub struct Google {
    pub account: GoogleAccount,
    pub endpoints: Endpoints,
    access: Mutex<Option<(String, Instant)>>,
}

impl Google {
    pub fn new(account: GoogleAccount, endpoints: Endpoints) -> Google {
        Google { account, endpoints, access: Mutex::new(None) }
    }

    /// A current access token.
    pub fn token(&self) -> Result<String, String> {
        let mut a = self.access.lock().unwrap();
        if let Some((t, until)) = a.as_ref() {
            if Instant::now() < *until {
                return Ok(t.clone());
            }
        }
        let v: Value = agent()
            .post(&self.endpoints.token)
            .send_form(&[("client_id", self.account.client_id.as_str()), ("client_secret", &self.account.client_secret), ("refresh_token", &self.account.refresh_token), ("grant_type", "refresh_token")])
            .map_err(|e| match explain(e) {
                m if m.contains("invalid_grant") || m.contains("expired or revoked") => ENDED.to_string(),
                m => m,
            })?
            .into_json()
            .map_err(|e| e.to_string())?;
        let t = v.get("access_token").and_then(Value::as_str).ok_or("Google sent no access token.")?.to_string();
        let secs = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).saturating_sub(60);
        *a = Some((t.clone(), Instant::now() + Duration::from_secs(secs)));
        Ok(t)
    }

    fn auth(&self, r: ureq::Request) -> Result<ureq::Request, String> {
        Ok(r.set("Authorization", &format!("Bearer {}", self.token()?)))
    }

    /// The albums this app made in Google Photos (the only ones it may see): title → id.
    pub fn app_albums(&self) -> Result<HashMap<String, String>, String> {
        let mut out = HashMap::new();
        let mut page: Option<String> = None;
        loop {
            let mut r = self.auth(agent().get(&format!("{}/v1/albums", self.endpoints.photos)))?.query("pageSize", "50").query("excludeNonAppCreatedData", "true");
            if let Some(p) = &page {
                r = r.query("pageToken", p);
            }
            let v: Value = r.call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
            for a in v.get("albums").and_then(Value::as_array).cloned().unwrap_or_default() {
                if let (Some(t), Some(id)) = (a.get("title").and_then(Value::as_str), a.get("id").and_then(Value::as_str)) {
                    out.insert(t.to_string(), id.to_string());
                }
            }
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(p) => page = Some(p.to_string()),
                None => return Ok(out),
            }
        }
    }

    pub fn create_album(&self, title: &str) -> Result<String, String> {
        let v: Value = self.auth(agent().post(&format!("{}/v1/albums", self.endpoints.photos)))?.send_json(json!({ "album": { "title": title } })).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        v.get("id").and_then(Value::as_str).map(String::from).ok_or_else(|| "Google made no album.".into())
    }

    /// Sends a file's bytes (`POST /v1/uploads`) and returns the upload token.
    pub fn upload_bytes(&self, file: &Path, name: &str, progress: &Arc<AtomicU64>) -> Result<String, String> {
        let len = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
        let f = std::fs::File::open(file).map_err(|e| format!("Can't read {}: {e}", file.display()))?;
        let r = self
            .auth(agent().post(&format!("{}/v1/uploads", self.endpoints.photos)))?
            .set("Content-Type", "application/octet-stream")
            .set("Content-Length", &len.to_string())
            .set("X-Goog-Upload-Protocol", "raw")
            .set("X-Goog-Upload-File-Name", name)
            .send(Counting(f, progress.clone()))
            .map_err(explain)?;
        let token = r.into_string().map_err(|e| e.to_string())?;
        if token.trim().is_empty() {
            return Err("Google sent no upload token.".into());
        }
        Ok(token.trim().to_string())
    }

    /// Makes the media item from an upload token, with its description, in an album when given. Returns its id.
    pub fn create_item(&self, token: &str, name: &str, description: Option<&str>, album: Option<&str>) -> Result<String, String> {
        let mut body = json!({ "newMediaItems": [{ "description": description.unwrap_or(""), "simpleMediaItem": { "uploadToken": token, "fileName": name } }] });
        if let Some(a) = album {
            body["albumId"] = json!(a);
        }
        let v: Value = self.auth(agent().post(&format!("{}/v1/mediaItems:batchCreate", self.endpoints.photos)))?.send_json(body).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        let r = v.pointer("/newMediaItemResults/0").ok_or("Google made no photo.")?;
        if let Some(id) = r.pointer("/mediaItem/id").and_then(Value::as_str) {
            return Ok(id.to_string());
        }
        Err(format!("Google refused the photo: {}", r.pointer("/status/message").and_then(Value::as_str).unwrap_or("no reason given")))
    }

    /// Takeout archives in Drive (`takeout-…zip` / `.tgz`), newest first: id, name, size.
    pub fn drive_takeouts(&self) -> Result<Vec<(String, String, u64)>, String> {
        let q = "name contains 'takeout-' and trashed = false and (name contains '.zip' or name contains '.tgz')";
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut r = self.auth(agent().get(&format!("{}/drive/v3/files", self.endpoints.drive)))?.query("q", q).query("orderBy", "createdTime desc").query("fields", "nextPageToken,files(id,name,size)").query("pageSize", "100");
            if let Some(p) = &page {
                r = r.query("pageToken", p);
            }
            let v: Value = r.call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
            for f in v.get("files").and_then(Value::as_array).cloned().unwrap_or_default() {
                let size = f.get("size").and_then(|s| s.as_str().and_then(|s| s.parse().ok()).or_else(|| s.as_u64())).unwrap_or(0);
                if let (Some(id), Some(name)) = (f.get("id").and_then(Value::as_str), f.get("name").and_then(Value::as_str)) {
                    out.push((id.to_string(), name.to_string(), size));
                }
            }
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(p) => page = Some(p.to_string()),
                None => return Ok(out),
            }
        }
    }

    /// Downloads a Drive file to `to` (a `.part` file first), counting the bytes.
    pub fn drive_download(&self, id: &str, to: &Path, progress: &Arc<AtomicU64>) -> Result<(), String> {
        let r = self.auth(agent().get(&format!("{}/drive/v3/files/{id}", self.endpoints.drive)))?.query("alt", "media").call().map_err(explain)?;
        let part = to.with_extension("part");
        let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut rd = r.into_reader();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = rd.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n]).map_err(|e| if e.raw_os_error() == Some(28) { "Failed: disk full".to_string() } else { e.to_string() })?;
            progress.fetch_add(n as u64, Ordering::Relaxed);
        }
        drop(f);
        std::fs::rename(&part, to).map_err(|e| e.to_string())
    }
}

/// Google Photos as a destination (spec 3.5): the bytes go up unchanged; the description and app-made albums go
/// with them; date and place come from inside the file; favourites can't be set.
pub struct GooglePhotosDestination {
    pub google: Google,
    /// Everything into this one app-made album, instead of albums named as at the source.
    pub one_album: Option<String>,
    albums: Mutex<Option<HashMap<String, String>>>,
}

impl GooglePhotosDestination {
    pub fn new(google: Google) -> GooglePhotosDestination {
        GooglePhotosDestination { google, one_album: None, albums: Mutex::new(None) }
    }

    /// The id of the app-made album with this title, making it when missing.
    fn album(&self, title: &str) -> Result<String, String> {
        let mut cache = self.albums.lock().unwrap();
        if cache.is_none() {
            *cache = Some(self.google.app_albums()?);
        }
        let map = cache.as_mut().unwrap();
        if let Some(id) = map.get(title) {
            return Ok(id.clone());
        }
        let id = self.google.create_album(title)?;
        map.insert(title.to_string(), id.clone());
        Ok(id)
    }
}

impl Destination for GooglePhotosDestination {
    fn describe(&self) -> String {
        "Google Photos".into()
    }

    fn key(&self) -> String {
        format!("google:{}", self.google.account.client_id)
    }

    fn drops(&self, assets: &[Asset]) -> Vec<String> {
        let mut out = Vec::new();
        // Said whenever Google Photos is the destination (spec 3.5, design/layout.md notice line).
        out.push("Google Photos can't receive favourites.".to_string());
        if assets.iter().any(|a| a.location.is_some() && a.sidecar.is_none()) {
            out.push("Google takes the date and place only from inside each file.".to_string());
        }
        out
    }

    /// Google lets the app see only what it made, so what was sent before is known from the app's own record.
    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        for it in items.iter_mut() {
            if it.sent_as.is_some() {
                it.status = crate::transfer::Status::AlreadyThere;
            }
        }
        Ok(())
    }

    fn put(&self, asset: &Asset, file: &Path, _live_video: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        // A Live Photo's video has no place of its own in Google Photos: it is left out, the still goes.
        if asset.is_live_video && asset.kind == Kind::Video {
            return Ok(Sent::new("skipped:live-video"));
        }
        let token = self.google.upload_bytes(file, &asset.filename, progress)?;
        let album = match self.one_album.as_ref().or(asset.albums.first()) {
            Some(t) => Some(self.album(t)?),
            None => None,
        };
        self.google.create_item(&token, &asset.filename, asset.description.as_deref(), album.as_deref()).map(Sent::new)
    }
}

/// Counts the bytes read through it, for progress.
struct Counting<R>(R, Arc<AtomicU64>);
impl<R: Read> Read for Counting<R> {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(b)?;
        self.1.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// The folder at the top of the user's Drive that receives everything (spec 3.6).
pub const DRIVE_FOLDER: &str = "Syncher";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
/// The mark (an app property) on the app's own Syncher folder, so it is found again even if renamed.
const MARK: (&str, &str) = ("gallerySyncher", "root");

/// Text for a Drive search, quoted.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

impl Google {
    /// Every page of a Drive file search.
    fn drive_search(&self, q: &str, fields: &str) -> Result<Vec<Value>, String> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut r = self.auth(agent().get(&format!("{}/drive/v3/files", self.endpoints.drive)))?.query("q", q).query("fields", &format!("nextPageToken,files({fields})")).query("pageSize", "1000");
            if let Some(p) = &page {
                r = r.query("pageToken", p);
            }
            let v: Value = r.call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
            out.extend(v.get("files").and_then(Value::as_array).cloned().unwrap_or_default());
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(p) => page = Some(p.to_string()),
                None => return Ok(out),
            }
        }
    }

    /// Makes a Drive folder (at the top of Drive without a parent) and returns its id.
    fn drive_make_folder(&self, name: &str, parent: Option<&str>) -> Result<String, String> {
        let mut body = json!({ "name": name, "mimeType": FOLDER_MIME });
        match parent {
            Some(p) => body["parents"] = json!([p]),
            None => body["appProperties"] = json!({ MARK.0: MARK.1 }),
        }
        let v: Value = self.auth(agent().post(&format!("{}/drive/v3/files", self.endpoints.drive)))?.query("fields", "id").send_json(body).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        v.get("id").and_then(Value::as_str).map(String::from).ok_or_else(|| "Google Drive made no folder.".into())
    }

    /// Uploads `len` bytes as a new Drive file described by `meta` (a resumable upload, so large videos go in one
    /// stream). Returns the file's id.
    fn drive_upload(&self, body: impl Read, len: u64, meta: &Value) -> Result<String, String> {
        let start = self
            .auth(agent().post(&format!("{}/upload/drive/v3/files", self.endpoints.drive)))?
            .query("uploadType", "resumable")
            .query("fields", "id")
            .set("X-Upload-Content-Length", &len.to_string())
            .send_json(meta.clone())
            .map_err(explain)?;
        let session = start.header("Location").ok_or("Google Drive didn't start the upload.")?.to_string();
        if !under(&session, &self.endpoints.drive) {
            // The sign-in token goes only to Google Drive's own address, whatever the answer names.
            return Err("Google Drive answered with an upload address that isn't its own.".into());
        }
        let v: Value = self.auth(agent().put(&session))?.set("Content-Length", &len.to_string()).send(body).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        v.get("id").and_then(Value::as_str).map(String::from).ok_or_else(|| "Google Drive kept no file.".into())
    }
}

/// Google Drive as a destination (spec 3.6): the bytes go up unchanged into the app's own folder Syncher at the top
/// of the user's Drive, each file in a sub-folder named after its first album (files in no album sit in Syncher
/// itself). The description, capture date (as the file's modified time) and favourite (as Drive's star) go with
/// it; an `.xmp` sidecar beside it keeps the rest, as in a folder.
pub struct GoogleDriveDestination {
    pub google: Google,
    /// Folder ids by album name; "" is Syncher itself.
    folders: Mutex<Option<HashMap<String, String>>>,
}

impl GoogleDriveDestination {
    pub fn new(google: Google) -> GoogleDriveDestination {
        GoogleDriveDestination { google, folders: Mutex::new(None) }
    }

    /// Syncher and its album folders as Drive has them now; `None` when there is no Syncher yet.
    fn read_folders(&self) -> Result<Option<HashMap<String, String>>, String> {
        let q = format!("appProperties has {{ key={} and value={} }} and mimeType = {} and trashed = false", quoted(MARK.0), quoted(MARK.1), quoted(FOLDER_MIME));
        let Some(root) = self.google.drive_search(&q, "id")?.first().and_then(|f| f.get("id")?.as_str().map(String::from)) else { return Ok(None) };
        let mut map = HashMap::from([(String::new(), root.clone())]);
        let q = format!("{} in parents and mimeType = {} and trashed = false", quoted(&root), quoted(FOLDER_MIME));
        for f in self.google.drive_search(&q, "id,name")? {
            if let (Some(id), Some(name)) = (f.get("id").and_then(Value::as_str), f.get("name").and_then(Value::as_str)) {
                map.entry(name.to_string()).or_insert_with(|| id.to_string());
            }
        }
        Ok(Some(map))
    }

    /// The id of the folder for this album ("" for Syncher), making Syncher and the album folder when missing.
    fn folder(&self, album: &str) -> Result<String, String> {
        let mut cache = self.folders.lock().unwrap();
        if cache.is_none() {
            *cache = self.read_folders()?;
        }
        if cache.is_none() {
            let root = self.google.drive_make_folder(DRIVE_FOLDER, None)?;
            *cache = Some(HashMap::from([(String::new(), root)]));
        }
        let map = cache.as_mut().unwrap();
        if let Some(id) = map.get(album) {
            return Ok(id.clone());
        }
        let id = self.google.drive_make_folder(album, Some(&map[""]))?;
        map.insert(album.to_string(), id.clone());
        Ok(id)
    }
}

/// A file Drive has: size, SHA-1 (lower case) when Drive knows it, and id.
type DriveFile = (u64, Option<String>, String);

/// The folder a file goes into: its first album's name, or "" for Syncher itself.
fn drive_album(a: &Asset) -> String {
    a.albums.first().map(|s| s.trim().to_string()).unwrap_or_default()
}

impl Destination for GoogleDriveDestination {
    fn describe(&self) -> String {
        format!("Google Drive ({DRIVE_FOLDER})")
    }

    fn key(&self) -> String {
        format!("drive:{}", self.google.account.client_id)
    }

    /// Drive itself says what it has: a file of the same name and size in the same folder, with the same SHA-1 when
    /// it is known on both sides.
    fn check(&self, items: &mut [Item]) -> Result<(), String> {
        let Some(folders) = self.read_folders()? else { return Ok(()) };
        let mut have: HashMap<(String, String), Vec<DriveFile>> = HashMap::new();
        let mut order: Vec<_> = folders.iter().collect();
        order.sort();
        for (album, id) in order {
            let q = format!("{} in parents and mimeType != {} and trashed = false", quoted(id), quoted(FOLDER_MIME));
            for f in self.google.drive_search(&q, "id,name,size,sha1Checksum")? {
                let size = f.get("size").and_then(|s| s.as_str().and_then(|s| s.parse().ok()).or_else(|| s.as_u64())).unwrap_or(0);
                let sha1 = f.get("sha1Checksum").and_then(Value::as_str).map(str::to_lowercase);
                if let (Some(id), Some(name)) = (f.get("id").and_then(Value::as_str), f.get("name").and_then(Value::as_str)) {
                    have.entry((album.clone(), name.to_string())).or_default().push((size, sha1, id.to_string()));
                }
            }
        }
        *self.folders.lock().unwrap() = Some(folders);
        for it in items.iter_mut() {
            let Some(found) = have.get(&(drive_album(&it.asset), it.asset.filename.clone())) else { continue };
            let same = found.iter().find(|(size, sha1, _)| {
                *size == it.asset.size && match (sha1, &it.sha1) {
                    (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                    _ => true,
                }
            });
            if let Some((_, _, id)) = same {
                it.status = crate::transfer::Status::AlreadyThere;
                it.sent_as = Some(id.clone());
            }
        }
        Ok(())
    }

    fn put(&self, a: &Asset, file: &Path, _live_video: Option<&str>, progress: &Arc<AtomicU64>) -> Result<Sent, String> {
        let parent = self.folder(&drive_album(a))?;
        let created = a.created().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let mut meta = json!({ "name": a.filename, "parents": [parent], "modifiedTime": created, "starred": a.favorite });
        if let Some(d) = a.description.as_deref().filter(|d| !d.is_empty()) {
            meta["description"] = json!(d);
        }
        let len = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
        let f = std::fs::File::open(file).map_err(|e| format!("Can't read {}: {e}", file.display()))?;
        let id = self.google.drive_upload(Counting(f, progress.clone()), len, &meta)?;
        // The sidecar beside it, as in a folder: the one at the source, or one written when there is more to keep.
        let xmp = match &a.sidecar {
            Some(s) => Some(std::fs::read(s).map_err(|e| format!("Can't read {}: {e}", s.display()))?),
            None if a.has_extra_metadata() => Some(crate::xmp::write(a).into_bytes()),
            None => None,
        };
        if let Some(bytes) = xmp {
            let side = json!({ "name": format!("{}.xmp", a.filename), "parents": meta["parents"], "modifiedTime": created });
            self.google.drive_upload(bytes.as_slice(), bytes.len() as u64, &side)?;
        }
        Ok(Sent::new(id))
    }
}

/// Fetches the Drive Takeout archives into `into` (kept between runs, fetched again only when the size changed),
/// for the Takeout source to read in place. Returns the local paths.
pub fn fetch_drive_takeouts(google: &Google, into: &Path, progress: &Arc<AtomicU64>) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (id, name, size) in google.drive_takeouts()? {
        let safe: String = name.chars().map(|c| if "/\\:".contains(c) { '_' } else { c }).collect();
        let to = into.join(safe);
        if std::fs::metadata(&to).map(|m| m.len()).ok() != Some(size) || size == 0 {
            google.drive_download(&id, &to, progress)?;
        }
        out.push(to);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_goes_only_to_drives_own_upload_address() {
        let drive = "https://www.googleapis.com";
        assert!(under("https://www.googleapis.com/upload/drive/v3/files?upload_id=x", drive));
        for other in ["https://www.googleapis.com.evil.example/upload", "https://evil.example/upload", "http://www.googleapis.com/upload"] {
            assert!(!under(other, drive), "{other}");
        }
    }

    #[test]
    fn a_desktop_client_file_is_read_and_other_kinds_are_explained() {
        let desktop = r#"{"installed":{"client_id":"123-abc.apps.googleusercontent.com","project_id":"my-photos","auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token","client_secret":"GOCSPX-test","redirect_uris":["http://localhost"]}}"#;
        let c = read_client(desktop).unwrap();
        assert_eq!(c, GoogleClient { client_id: "123-abc.apps.googleusercontent.com".into(), client_secret: "GOCSPX-test".into(), project_id: "my-photos".into() });
        let web = desktop.replace("installed", "web");
        assert!(read_client(&web).unwrap_err().contains("Desktop app"), "a Web client can't use the loopback sign-in");
        assert_eq!(read_client(&web).unwrap_err(), "This is a \"Web application\" client. Import a Desktop app client (step 6 of the guide).");
        assert_eq!(read_client("not json").unwrap_err(), "This isn't a Google client file.");
        assert_eq!(read_client(r#"{"something":"else"}"#).unwrap_err(), "This isn't a Google client file.");
        assert!(read_client(r#"{"installed":{"client_id":"x"}}"#).unwrap_err().contains("client_secret"));
        assert!(read_client(r#"{"type":"service_account"}"#).unwrap_err().contains("service account"));
    }

    #[test]
    fn pkce_uses_real_sha256_and_url_safe_base64() {
        // FIPS 180-4 test vector for "abc".
        let h = sha256(b"abc");
        assert_eq!(h.iter().map(|b| format!("{b:02x}")).collect::<String>(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // RFC 7636 appendix B: the verifier and its challenge.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(b64url(&sha256(verifier.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(enc("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn the_consent_address_asks_for_the_scopes_with_pkce() {
        let s = SignIn::start("my-client.apps.googleusercontent.com", &Endpoints::default()).unwrap();
        assert!(s.url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?client_id=my-client.apps.googleusercontent.com"));
        assert!(s.url.contains("code_challenge_method=S256") && s.url.contains("access_type=offline"));
        assert!(s.url.contains(&enc(SCOPES)) && s.url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A"));
    }

    /// A stand-in for Google's services: answers each request in turn from `replies` and records what it got.
    fn fake(replies: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let base = url.clone();
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut c, _) = l.accept().unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = c.read(&mut buf).unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let t = String::from_utf8_lossy(&got).to_string();
                    if let Some(end) = t.find("\r\n\r\n") {
                        let len: usize = t[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                        if got.len() >= end + 4 + len {
                            break;
                        }
                    }
                }
                // "LOCATION" answers a resumable upload's start with where to send the bytes.
                let (extra, reply) = if reply == "LOCATION" { (format!("Location: {base}/upload-session\r\n"), "") } else { (String::new(), reply) };
                write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                seen.push(String::from_utf8_lossy(&got).to_string());
            }
            seen
        });
        (url, h)
    }

    fn account() -> GoogleAccount {
        GoogleAccount { client_id: "cid".into(), client_secret: "secret".into(), refresh_token: "refresh".into(), ..Default::default() }
    }

    fn endpoints(url: &str) -> Endpoints {
        Endpoints { auth: url.into(), token: format!("{url}/token"), revoke: format!("{url}/revoke"), photos: url.into(), drive: url.into() }
    }

    /// Plays the browser: comes back to the sign-in's loopback address with a code, as Google does.
    fn come_back(url: &str, extra: &str) -> std::thread::JoinHandle<String> {
        let param = |k: &str| url.split(['?', '&']).find_map(|kv| kv.strip_prefix(&format!("{k}="))).unwrap().to_string();
        let redirect = param("redirect_uri").replace("%3A", ":").replace("%2F", "/");
        let back = format!("{redirect}/?state={}{extra}", param("state"));
        std::thread::spawn(move || {
            let mut s = std::net::TcpStream::connect(back.trim_start_matches("http://").split('/').next().unwrap()).unwrap();
            let path = &back[back.find("/?").unwrap()..];
            write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        })
    }

    #[test]
    fn signing_out_revokes_the_token_at_google() {
        let (url, h) = fake(vec!["{}"]);
        revoke("the-refresh-token", &endpoints(&url)).unwrap();
        let seen = h.join().unwrap();
        assert!(seen[0].starts_with("POST /revoke"), "{}", seen[0]);
        assert!(seen[0].ends_with("token=the-refresh-token"), "{}", seen[0]);
        assert_eq!(Endpoints::default().revoke, "https://oauth2.googleapis.com/revoke");
    }

    #[test]
    fn a_waiting_sign_in_can_be_cancelled() {
        let s = SignIn::start("cid", &Endpoints::default()).unwrap();
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let c = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            c.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        let e = s.finish_until("cid", "secret", &Endpoints::default(), Duration::from_secs(60), &cancel).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(5), "stopped at once");
        assert_eq!(e, CANCELLED);
    }

    #[test]
    fn a_time_limited_sign_in_keeps_when_it_ends() {
        let (url, h) = fake(vec![r#"{"access_token":"at","expires_in":3599,"refresh_token":"rt","refresh_token_expires_in":604799}"#]);
        let ep = endpoints(&url);
        let s = SignIn::start("cid", &ep).unwrap();
        let browser = come_back(&s.url, "&code=c1");
        let a = s.finish("cid", "secret", &ep, Duration::from_secs(10)).unwrap();
        assert!(browser.join().unwrap().contains("Signed in"));
        let now = chrono::Utc::now().timestamp();
        let ends = a.ends_at.expect("Google said when the sign-in ends");
        assert!((ends - (now + 604799)).abs() < 5, "{ends} vs {now}");
        assert_eq!(a.refresh_token, "rt");
        h.join().unwrap();
        // Without the field (a published client), the sign-in lasts: no end is kept.
        let (url, h) = fake(vec![r#"{"access_token":"at","refresh_token":"rt2"}"#]);
        let ep = endpoints(&url);
        let s = SignIn::start("cid", &ep).unwrap();
        let browser = come_back(&s.url, "&code=c2");
        assert_eq!(s.finish("cid", "secret", &ep, Duration::from_secs(10)).unwrap().ends_at, None);
        browser.join().unwrap();
        h.join().unwrap();
        // Old vaults have no such field.
        let old: GoogleAccount = serde_json::from_str(r#"{"client_id":"c","client_secret":"s","refresh_token":"r"}"#).unwrap();
        assert_eq!(old.ends_at, None);
    }

    #[test]
    fn declining_in_the_browser_is_said_plainly() {
        let s = SignIn::start("cid", &Endpoints::default()).unwrap();
        let browser = come_back(&s.url, "&error=access_denied");
        let e = s.finish("cid", "secret", &Endpoints::default(), Duration::from_secs(10)).unwrap_err();
        browser.join().unwrap();
        assert_eq!(e, "You declined access in the browser.");
    }

    #[test]
    fn a_refused_refresh_token_means_the_sign_in_has_ended() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            while !String::from_utf8_lossy(&got).contains("grant_type=refresh_token") {
                let n = c.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
            }
            let body = r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#;
            write!(c, "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let e = Google::new(account(), endpoints(&url)).token().unwrap_err();
        assert!(is_ended(&e), "{e}");
        assert_eq!(e, ENDED);
        assert!(!is_ended("Google didn't answer (timeout)."));
    }

    #[test]
    fn a_photo_goes_up_with_its_description_into_an_app_album() {
        let (url, h) = fake(vec![
            r#"{"access_token":"at1","expires_in":3600}"#,
            "upload-token-1",
            r#"{"albums":[{"id":"alb-old","title":"Other"}]}"#,
            r#"{"id":"alb-new","title":"Beach 2019"}"#,
            r#"{"newMediaItemResults":[{"uploadToken":"upload-token-1","status":{"message":"Success"},"mediaItem":{"id":"item-1"}}]}"#,
        ]);
        let ep = endpoints(&url);
        let dest = GooglePhotosDestination::new(Google::new(account(), ep));
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("IMG_1.jpg");
        std::fs::write(&file, b"jpeg bytes").unwrap();
        let mut a = crate::folder::FolderSource::new(d.path(), None);
        a.types.image.push(".jpg".into());
        use crate::transfer::Source;
        let mut asset = a.list().unwrap().remove(0);
        asset.description = Some("Sunset".into());
        asset.albums = vec!["Beach 2019".into()];
        asset.favorite = true;
        let p = Arc::new(AtomicU64::new(0));
        assert_eq!(dest.put(&asset, &file, None, &p).unwrap(), Sent::new("item-1"));
        assert_eq!(p.load(Ordering::Relaxed), 10, "bytes counted");
        assert_eq!(dest.drops(&[asset]), vec!["Google Photos can't receive favourites.".to_string()]);
        let seen = h.join().unwrap();
        assert!(seen[0].starts_with("POST /token") && seen[0].contains("grant_type=refresh_token"));
        assert!(seen[1].starts_with("POST /v1/uploads") && seen[1].contains("X-Goog-Upload-Protocol: raw") && seen[1].ends_with("jpeg bytes"));
        assert!(seen[1].contains("Authorization: Bearer at1"), "the token is reused");
        assert!(seen[2].starts_with("GET /v1/albums?pageSize=50&excludeNonAppCreatedData=true"));
        assert!(seen[3].starts_with("POST /v1/albums") && seen[3].contains("Beach 2019"));
        assert!(seen[4].contains("\"albumId\":\"alb-new\"") && seen[4].contains("\"description\":\"Sunset\""));
    }

    #[test]
    fn one_chosen_album_takes_everything() {
        let (url, h) = fake(vec![
            r#"{"access_token":"at","expires_in":3600}"#,
            "tok",
            r#"{"albums":[]}"#,
            r#"{"id":"alb-trip"}"#,
            r#"{"newMediaItemResults":[{"mediaItem":{"id":"item-9"}}]}"#,
        ]);
        let ep = endpoints(&url);
        let mut dest = GooglePhotosDestination::new(Google::new(account(), ep));
        dest.one_album = Some("Trip".into());
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("IMG_2.jpg");
        std::fs::write(&file, b"x").unwrap();
        let mut src = crate::folder::FolderSource::new(d.path(), None);
        src.types.image.push(".jpg".into());
        use crate::transfer::Source;
        let mut asset = src.list().unwrap().remove(0);
        asset.albums = vec!["Beach".into()];
        dest.put(&asset, &file, None, &Arc::new(AtomicU64::new(0))).unwrap();
        let seen = h.join().unwrap();
        assert!(seen[3].contains("\"title\":\"Trip\"") && !seen[3].contains("Beach"), "{}", seen[3]);
        assert!(seen[4].contains("\"albumId\":\"alb-trip\""));
    }

    #[test]
    fn drive_takeouts_are_listed_and_fetched_once() {
        let (url, h) = fake(vec![
            r#"{"access_token":"at","expires_in":3600}"#,
            r#"{"files":[{"id":"f1","name":"takeout-20261101T000000Z-001.zip","size":"5"}]}"#,
            "PK\u{3}\u{4}x",
            r#"{"files":[{"id":"f1","name":"takeout-20261101T000000Z-001.zip","size":"5"}]}"#,
        ]);
        let ep = endpoints(&url);
        let g = Google::new(account(), ep);
        let d = tempfile::tempdir().unwrap();
        let p = Arc::new(AtomicU64::new(0));
        let got = fetch_drive_takeouts(&g, d.path(), &p).unwrap();
        assert_eq!(got, vec![d.path().join("takeout-20261101T000000Z-001.zip")]);
        assert_eq!(std::fs::read(&got[0]).unwrap(), b"PK\x03\x04x");
        // Same size: not fetched again (the stand-in has no reply for a second download).
        assert_eq!(fetch_drive_takeouts(&g, d.path(), &p).unwrap(), got);
        let seen = h.join().unwrap();
        assert!(seen[1].starts_with("GET /drive/v3/files?q=") && seen[2].starts_with("GET /drive/v3/files/f1?alt=media"));
    }

    fn one_jpeg(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf, Asset) {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join(name);
        std::fs::write(&file, bytes).unwrap();
        let mut src = crate::folder::FolderSource::new(d.path(), None);
        src.types.image.push(".jpg".into());
        use crate::transfer::Source;
        let asset = src.list().unwrap().remove(0);
        (d, file, asset)
    }

    #[test]
    fn drive_gets_a_syncher_folder_with_album_folders_and_the_file_with_its_details() {
        let (url, h) = fake(vec![
            r#"{"access_token":"at","expires_in":3600}"#,
            r#"{"files":[]}"#,
            r#"{"id":"root-1"}"#,
            r#"{"id":"alb-1"}"#,
            "LOCATION",
            r#"{"id":"file-1"}"#,
            "LOCATION",
            r#"{"id":"xmp-1"}"#,
        ]);
        let dest = GoogleDriveDestination::new(Google::new(account(), endpoints(&url)));
        let (_d, file, mut asset) = one_jpeg("IMG_1.jpg", b"jpeg bytes");
        asset.albums = vec!["Beach 2019".into(), "Best".into()];
        asset.description = Some("Sunset".into());
        asset.favorite = true;
        asset.taken = Some(chrono::DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().with_timezone(&chrono::Utc));
        let p = Arc::new(AtomicU64::new(0));
        assert_eq!(dest.put(&asset, &file, None, &p).unwrap(), Sent::new("file-1"));
        assert_eq!(p.load(Ordering::Relaxed), 10, "only the photo's bytes are counted");
        assert_eq!(dest.describe(), "Google Drive (Syncher)");
        let seen = h.join().unwrap();
        assert!(seen[1].starts_with("GET /drive/v3/files?q=appProperties+has") || seen[1].starts_with("GET /drive/v3/files?q=appProperties%20has"), "{}", seen[1]);
        assert!(seen[2].starts_with("POST /drive/v3/files") && seen[2].contains(r#""name":"Syncher""#) && seen[2].contains(r#""appProperties":{"gallerySyncher":"root"}"#) && !seen[2].contains("parents"), "{}", seen[2]);
        assert!(seen[3].contains(r#""name":"Beach 2019""#) && seen[3].contains(r#""parents":["root-1"]"#), "the first album is the folder: {}", seen[3]);
        assert!(seen[4].starts_with("POST /upload/drive/v3/files?uploadType=resumable") && seen[4].contains("X-Upload-Content-Length: 10"), "{}", seen[4]);
        for part in [r#""name":"IMG_1.jpg""#, r#""parents":["alb-1"]"#, r#""modifiedTime":"2019-08-03T10:20:30.000Z""#, r#""starred":true"#, r#""description":"Sunset""#] {
            assert!(seen[4].contains(part), "{part} in {}", seen[4]);
        }
        assert!(seen[5].starts_with("PUT /upload-session") && seen[5].ends_with("jpeg bytes"), "{}", seen[5]);
        assert!(seen[6].contains(r#""name":"IMG_1.jpg.xmp""#) && seen[6].contains(r#""parents":["alb-1"]"#));
        assert!(seen[7].starts_with("PUT /upload-session") && seen[7].contains("xmp"), "{}", seen[7]);
    }

    #[test]
    fn drive_says_what_it_already_has_by_folder_name_size_and_sha1() {
        let (url, h) = fake(vec![
            r#"{"access_token":"at","expires_in":3600}"#,
            r#"{"files":[{"id":"root-1"}]}"#,
            r#"{"files":[{"id":"alb-1","name":"Beach"}]}"#,
            r#"{"files":[{"id":"d-1","name":"IMG_1.jpg","size":"10","sha1Checksum":"ABC"},{"id":"d-2","name":"IMG_2.jpg","size":"10"}]}"#,
            r#"{"files":[{"id":"d-1","name":"IMG_1.jpg","size":"10","sha1Checksum":"abc"}]}"#,
        ]);
        let dest = GoogleDriveDestination::new(Google::new(account(), endpoints(&url)));
        let (_d, _file, asset) = one_jpeg("IMG_1.jpg", b"jpeg bytes");
        let item = |name: &str, album: Option<&str>, sha1: Option<&str>| {
            let mut a = asset.clone();
            a.filename = name.into();
            a.albums = album.map(|s| vec![s.to_string()]).unwrap_or_default();
            Item { asset: a, selected: true, status: crate::transfer::Status::Waiting, sha1: sha1.map(String::from), sent_as: None }
        };
        let mut items = vec![
            item("IMG_1.jpg", Some("Beach"), Some("abc")),
            item("IMG_1.jpg", None, Some("def")),
            item("IMG_2.jpg", None, None),
            item("IMG_3.jpg", Some("Beach"), None),
        ];
        // Syncher is listed first, then the album folders by name.
        dest.check(&mut items).unwrap();
        h.join().unwrap();
        let states: Vec<bool> = items.iter().map(|i| i.status == crate::transfer::Status::AlreadyThere).collect();
        assert_eq!(states, vec![true, false, true, false]);
    }
}
