//! Talking to an Immich server the way its mobile apps do (SPECIFICATION sections 1 and 2; survey fnd_1–fnd_5).

use crate::asset::{Asset, Kind, Location, Origin};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// The server's version, as `/server/version` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A server that answered: where its API lives and what version it runs.
#[derive(Clone, Debug)]
pub struct Server {
    agent: ureq::Agent,
    /// The API base, ending in `/api` (or whatever `.well-known/immich` names), no trailing slash.
    pub api: String,
    pub version: Version,
    token: Option<String>,
}

/// An album on the server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub count: u64,
    pub description: String,
}

/// What `bulk-upload-check` says about one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub id: String,
    /// The server already has it: the existing asset's id.
    pub existing: Option<String>,
}

/// What an upload did.
#[derive(Clone, Debug, PartialEq)]
pub struct Uploaded {
    pub id: String,
    pub duplicate: bool,
}

/// The media types the server accepts, as lower-case extensions with the dot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaTypes {
    pub image: Vec<String>,
    pub video: Vec<String>,
}

impl MediaTypes {
    pub fn kind(&self, extension: &str) -> Option<Kind> {
        if self.image.iter().any(|e| e == extension) {
            Some(Kind::Photo)
        } else if self.video.iter().any(|e| e == extension) {
            Some(Kind::Video)
        } else {
            None
        }
    }
}

fn agent(trust_self_signed: bool) -> ureq::Agent {
    let mut b = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(120))
        .timeout_write(Duration::from_secs(600))
        .user_agent(&format!("GallerySyncher/{}", env!("CARGO_PKG_VERSION")));
    if trust_self_signed {
        b = b.tls_config(Arc::new(insecure_tls()));
    }
    b.build()
}

fn insecure_tls() -> rustls::ClientConfig {
    #[derive(Debug)]
    struct Any;
    impl rustls::client::danger::ServerCertVerifier for Any {
        fn verify_server_cert(
            &self,
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &[rustls::pki_types::CertificateDer<'_>],
            _: &rustls::pki_types::ServerName<'_>,
            _: &[u8],
            _: rustls::pki_types::UnixTime,
        ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &rustls::pki_types::CertificateDer<'_>,
            _: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            rustls::crypto::ring::default_provider().signature_verification_algorithms.supported_schemes()
        }
    }
    rustls::ClientConfig::builder().dangerous().with_custom_certificate_verifier(Arc::new(Any)).with_no_client_auth()
}

/// The server's own message from an error body, with the first field it rejected when it names one
/// ("Validation failed (duration: Invalid input: expected number, received NaN)").
fn server_message(body: &str) -> String {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return body.chars().take(200).collect() };
    let text = |m: &Value| m.as_str().map(String::from).unwrap_or_else(|| m.to_string());
    let Some(message) = v.get("message").map(text) else { return body.chars().take(200).collect() };
    let first = v.pointer("/errors/0");
    let field = first.and_then(|e| e.get("path")).and_then(Value::as_array).map(|p| p.iter().map(text).collect::<Vec<_>>().join("."));
    match (field, first.and_then(|e| e.get("message")).map(text)) {
        (Some(f), Some(why)) if !f.is_empty() => format!("{message} ({f}: {why})"),
        (_, Some(why)) => format!("{message} ({why})"),
        _ => message,
    }
}

/// Turns a ureq error into a sentence for the user, with the server's own message when it sent one.
fn explain(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            format!("The server answered {code}: {}", server_message(&body))
        }
        ureq::Error::Transport(t) => {
            let text = t.to_string();
            if text.contains("certificate") || text.contains("Certificate") {
                "The server's certificate isn't trusted.".into()
            } else {
                format!("No Immich server answered at this address ({text}).")
            }
        }
    }
}

/// Puts `https://` in front when no scheme was typed and drops trailing slashes.
pub fn normalise_url(url: &str) -> String {
    let url = url.trim().trim_end_matches('/');
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("https://{url}")
    }
}

impl Server {
    /// Finds the API (`/.well-known/immich`, else `<url>/api`), checks it answers `pong`, and reads its version.
    pub fn connect(url: &str, trust_self_signed: bool) -> Result<Server, String> {
        let base = normalise_url(url);
        let agent = agent(trust_self_signed);
        let mut api = format!("{base}/api");
        if let Ok(resp) = agent.get(&format!("{base}/.well-known/immich")).call() {
            if let Ok(v) = resp.into_json::<Value>() {
                if let Some(endpoint) = v.pointer("/api/endpoint").and_then(Value::as_str) {
                    api = if endpoint.starts_with("http") {
                        endpoint.trim_end_matches('/').to_string()
                    } else {
                        format!("{base}/{}", endpoint.trim_matches('/'))
                    };
                }
            }
        }
        let pong: Value = agent.get(&format!("{api}/server/ping")).call().map_err(explain)?.into_json().map_err(|_| {
            "Something answered at this address, but it isn't an Immich server.".to_string()
        })?;
        if pong.get("res").and_then(Value::as_str) != Some("pong") {
            return Err("Something answered at this address, but it isn't an Immich server.".into());
        }
        let v: Value = agent.get(&format!("{api}/server/version")).call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
        let version = Version { major: num("major"), minor: num("minor"), patch: num("patch") };
        Ok(Server { agent, api, version, token: None })
    }

    /// Uses a token saved earlier.
    pub fn with_token(mut self, token: &str) -> Server {
        self.token = Some(token.to_string());
        self
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// Signs in with email and password and keeps the token (`POST /auth/login`). Returns the token.
    pub fn login(&mut self, email: &str, password: &str) -> Result<String, String> {
        let resp = self
            .agent
            .post(&format!("{}/auth/login", self.api))
            .send_json(json!({ "email": email, "password": password }));
        let v: Value = match resp {
            Ok(r) => r.into_json().map_err(|e| e.to_string())?,
            Err(ureq::Error::Status(401, _)) => return Err("Wrong email or password.".into()),
            Err(e) => return Err(explain(e)),
        };
        let token = v.get("accessToken").and_then(Value::as_str).ok_or("The server sent no sign-in token.")?;
        self.token = Some(token.to_string());
        Ok(token.to_string())
    }

    /// Signs out (`POST /auth/logout`), ending the token on the server.
    pub fn logout(&mut self) -> Result<(), String> {
        let r = self.post("/auth/logout").call().map(|_| ()).map_err(explain);
        self.token = None;
        r
    }

    fn auth(&self, req: ureq::Request) -> ureq::Request {
        match &self.token {
            Some(t) => req.set("x-immich-user-token", t),
            None => req,
        }
    }
    fn get(&self, path: &str) -> ureq::Request {
        self.auth(self.agent.get(&format!("{}{path}", self.api)))
    }
    fn post(&self, path: &str) -> ureq::Request {
        self.auth(self.agent.post(&format!("{}{path}", self.api)))
    }
    fn put(&self, path: &str) -> ureq::Request {
        self.auth(self.agent.put(&format!("{}{path}", self.api)))
    }

    /// Who is signed in: `(name, email)`. Fails when the token is no longer valid.
    pub fn me(&self) -> Result<(String, String), String> {
        let v: Value = self.get("/users/me").call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Ok((s("name"), s("email")))
    }

    /// The photo and video extensions the server accepts (`GET /server/media-types`).
    pub fn media_types(&self) -> Result<MediaTypes, String> {
        let v: Value = self.get("/server/media-types").call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        let list = |k: &str| -> Vec<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_lowercase).collect())
                .unwrap_or_default()
        };
        Ok(MediaTypes { image: list("image"), video: list("video") })
    }

    /// Asks which SHA-1 checksums the server already has (`POST /assets/bulk-upload-check`), in batches of 5,000.
    /// `items` are `(id, sha1 hex)`; the ids come back as given.
    pub fn bulk_check(&self, items: &[(String, String)]) -> Result<Vec<Check>, String> {
        let mut out = Vec::with_capacity(items.len());
        for chunk in items.chunks(5000) {
            let body = json!({ "assets": chunk.iter().map(|(id, sum)| json!({"id": id, "checksum": sum})).collect::<Vec<_>>() });
            let v: Value = self.post("/assets/bulk-upload-check").send_json(body).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
            for r in v.get("results").and_then(Value::as_array).cloned().unwrap_or_default() {
                let id = r.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
                let rejected = r.get("action").and_then(Value::as_str) == Some("reject");
                let existing = if rejected {
                    Some(r.get("assetId").and_then(Value::as_str).unwrap_or_default().to_string())
                } else {
                    None
                };
                out.push(Check { id, existing });
            }
        }
        Ok(out)
    }

    /// Uploads one file as the mobile apps do: one multipart `POST /assets`, text fields before the file.
    /// `progress` counts the file's bytes as they go out.
    pub fn upload(
        &self,
        asset: &Asset,
        path: &Path,
        live_video_id: Option<&str>,
        progress: Option<Arc<AtomicU64>>,
    ) -> Result<Uploaded, String> {
        let mut fields: Vec<(&str, String)> = vec![
            ("fileCreatedAt", iso(asset.created())),
            ("fileModifiedAt", iso(asset.modified)),
            ("isFavorite", asset.favorite.to_string()),
        ];
        // The server checks the sidecar's type against `filename` when that field is sent
        // (`canUploadFile`, asset-media.service.ts), so with a sidecar the file part's own name carries it.
        if asset.sidecar.is_none() {
            fields.push(("filename", asset.filename.clone()));
        }
        if self.version.major < 3 {
            fields.push(("deviceAssetId", format!("{}-{}", asset.filename, asset.size)));
            fields.push(("deviceId", "gallery-syncher".into()));
        }
        if let Some(ms) = asset.duration_ms {
            fields.push(("duration", duration(ms, self.version.major)));
        }
        if asset.is_live_video {
            fields.push(("visibility", "hidden".into()));
        } else if asset.archived {
            fields.push(("visibility", "archive".into()));
        }
        if let Some(id) = live_video_id {
            fields.push(("livePhotoVideoId", id.to_string()));
        }
        let boundary = format!("----GallerySyncher{:016x}", rand_u64());
        let mut head = Vec::new();
        for (k, v) in &fields {
            write!(head, "--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").ok();
        }
        let file = std::fs::File::open(path).map_err(|e| format!("Can't read {}: {e}", path.display()))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(asset.size);
        write!(
            head,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"assetData\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n",
            asset.filename.replace('"', "_")
        )
        .ok();
        let mut tail = Vec::new();
        let sidecar = match &asset.sidecar {
            Some(p) => Some(std::fs::read(p).map_err(|e| format!("Can't read {}: {e}", p.display()))?),
            None => None,
        };
        tail.extend_from_slice(b"\r\n");
        if let Some(xmp) = &sidecar {
            write!(
                tail,
                "--{boundary}\r\nContent-Disposition: form-data; name=\"sidecarData\"; filename=\"{}.xmp\"\r\nContent-Type: application/xml\r\n\r\n",
                asset.filename.replace('"', "_")
            )
            .ok();
            tail.extend_from_slice(xmp);
            tail.extend_from_slice(b"\r\n");
        }
        write!(tail, "--{boundary}--\r\n").ok();
        let total = head.len() as u64 + len + tail.len() as u64;
        let body = std::io::Cursor::new(head).chain(Counting { inner: file, count: progress }).chain(std::io::Cursor::new(tail));
        let resp = self
            .post("/assets")
            .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
            .set("Content-Length", &total.to_string())
            .send(body)
            .map_err(explain)?;
        let v: Value = resp.into_json().map_err(|e| e.to_string())?;
        let id = v.get("id").and_then(Value::as_str).ok_or("The server didn't say what it made of the upload.")?;
        Ok(Uploaded { id: id.to_string(), duplicate: v.get("status").and_then(Value::as_str) == Some("duplicate") })
    }

    /// Every album the signed-in user can see (`GET /albums`).
    pub fn albums(&self) -> Result<Vec<Album>, String> {
        let v: Value = self.get("/albums").call().map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        Ok(v.as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|a| Album {
                id: a.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),
                name: a.get("albumName").and_then(Value::as_str).unwrap_or_default().to_string(),
                count: a.get("assetCount").and_then(Value::as_u64).unwrap_or(0),
                description: a.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
            })
            .collect())
    }

    /// Makes an album (`POST /albums`) and returns its id.
    pub fn create_album(&self, name: &str) -> Result<String, String> {
        self.create_album_described(name, "")
    }

    /// Makes an album with a description (automatic albums are marked "Made by Gallery Syncher").
    pub fn create_album_described(&self, name: &str, description: &str) -> Result<String, String> {
        let v: Value = self.post("/albums").send_json(json!({ "albumName": name, "description": description })).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
        v.get("id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "The server made no album.".into())
    }

    /// Puts assets into an album (`PUT /albums/{id}/assets`). Ones already there are fine.
    pub fn add_to_album(&self, album: &str, ids: &[String]) -> Result<(), String> {
        for chunk in ids.chunks(1000) {
            self.put(&format!("/albums/{album}/assets")).send_json(json!({ "ids": chunk })).map_err(explain)?;
        }
        Ok(())
    }

    /// Lists assets, everything or one album's, with their metadata (`POST /search/metadata`, page by page).
    pub fn assets(&self, album: Option<&str>) -> Result<Vec<RemoteAsset>, String> {
        let mut out = Vec::new();
        let mut page = 1u64;
        loop {
            let mut body = json!({ "page": page, "size": 1000, "withExif": true, "order": "asc" });
            if let Some(a) = album {
                body["albumIds"] = json!([a]);
            }
            let v: Value = self.post("/search/metadata").send_json(body).map_err(explain)?.into_json().map_err(|e| e.to_string())?;
            let items = v.pointer("/assets/items").and_then(Value::as_array).cloned().unwrap_or_default();
            out.extend(items.iter().filter_map(RemoteAsset::from_json));
            match v.pointer("/assets/nextPage") {
                Some(Value::String(next)) => page = next.parse().unwrap_or(page + 1),
                Some(Value::Number(n)) => page = n.as_u64().unwrap_or(page + 1),
                _ => break,
            }
        }
        Ok(out)
    }

    /// The server's own small picture of an asset (`GET /assets/{id}/thumbnail`, WebP or JPEG), for previews.
    pub fn thumbnail(&self, id: &str) -> Result<Vec<u8>, String> {
        let resp = self.get(&format!("/assets/{id}/thumbnail?size=thumbnail")).call().map_err(explain)?;
        let mut bytes = Vec::new();
        resp.into_reader().take(8 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    /// Writes an asset's original file to `to` (`GET /assets/{id}/original`).
    pub fn download(&self, id: &str, to: &mut dyn Write, progress: Option<Arc<AtomicU64>>) -> Result<u64, String> {
        let resp = self.get(&format!("/assets/{id}/original")).call().map_err(explain)?;
        let mut reader = Counting { inner: resp.into_reader(), count: progress };
        std::io::copy(&mut reader, to).map_err(|e| format!("The download stopped: {e}"))
    }
}

/// An asset as the server lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteAsset {
    pub id: String,
    pub filename: String,
    pub kind: Kind,
    pub size: u64,
    pub taken: DateTime<Utc>,
    pub modified: DateTime<Utc>,
    pub favorite: bool,
    pub location: Option<Location>,
    pub description: Option<String>,
    /// SHA-1, base64, as the server keeps it.
    pub checksum: String,
    pub live_video_id: Option<String>,
    pub hidden: bool,
    /// In the server's archive.
    pub archived: bool,
    /// The place Immich worked out from the GPS position.
    pub city: Option<String>,
    pub country: Option<String>,
    /// The capture time on the camera's own clock (Immich's `localDateTime`, local time labelled UTC).
    pub local: Option<chrono::NaiveDateTime>,
}

impl RemoteAsset {
    fn from_json(v: &Value) -> Option<RemoteAsset> {
        let s = |k: &str| v.get(k).and_then(Value::as_str);
        let date = |k: &str| s(k).and_then(|d| DateTime::parse_from_rfc3339(d).ok()).map(|d| d.with_timezone(&Utc));
        let exif = v.get("exifInfo");
        let ef = |k: &str| exif.and_then(|e| e.get(k)).and_then(Value::as_f64);
        let location = match (ef("latitude"), ef("longitude")) {
            (Some(latitude), Some(longitude)) => Some(Location { latitude, longitude }),
            _ => None,
        };
        let description = exif
            .and_then(|e| e.get("description"))
            .and_then(Value::as_str)
            .filter(|d| !d.trim().is_empty())
            .map(str::to_string);
        Some(RemoteAsset {
            id: s("id")?.to_string(),
            filename: s("originalFileName")?.to_string(),
            kind: if s("type") == Some("VIDEO") { Kind::Video } else { Kind::Photo },
            size: exif.and_then(|e| e.get("fileSizeInByte")).and_then(Value::as_u64).unwrap_or(0),
            // `localDateTime` is local time labelled UTC; `fileCreatedAt` is the real instant.
            taken: date("fileCreatedAt")?,
            modified: date("fileModifiedAt").or_else(|| date("fileCreatedAt"))?,
            favorite: v.get("isFavorite").and_then(Value::as_bool).unwrap_or(false),
            location,
            description,
            checksum: s("checksum").unwrap_or_default().to_string(),
            live_video_id: s("livePhotoVideoId").map(str::to_string),
            hidden: s("visibility") == Some("hidden"),
            archived: s("visibility") == Some("archive"),
            city: exif.and_then(|e| e.get("city")).and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string),
            country: exif.and_then(|e| e.get("country")).and_then(Value::as_str).filter(|c| !c.is_empty()).map(str::to_string),
            local: date("localDateTime").map(|d| d.naive_utc()),
        })
    }

    /// The shared asset record for this server asset (bytes still on the server).
    pub fn to_asset(&self) -> Asset {
        Asset {
            origin: Origin::Immich(self.id.clone()),
            filename: self.filename.clone(),
            relative: self.filename.clone(),
            kind: self.kind,
            size: self.size,
            modified: self.modified,
            taken: Some(self.taken),
            location: self.location,
            description: self.description.clone(),
            favorite: self.favorite,
            albums: Vec::new(),
            sidecar: None,
            live_video: None,
            is_live_video: self.hidden && self.kind == Kind::Video,
            inside_date: None,
            duration_ms: None,
            archived: self.archived,
        }
    }
}

/// A reader that adds what it reads to a shared counter.
struct Counting<R> {
    inner: R,
    count: Option<Arc<AtomicU64>>,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Some(c) = &self.count {
            c.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(n)
    }
}

/// ISO-8601 with milliseconds and `Z`, as the mobile app sends dates.
pub fn iso(d: DateTime<Utc>) -> String {
    d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// Immich's duration text, `H:MM:SS.mmm`.
/// A video's length as the server wants it: whole milliseconds from Immich 3 on, "H:MM:SS.fff" before.
pub fn duration(ms: u64, major: u32) -> String {
    if major >= 3 {
        return ms.to_string();
    }
    format!("{}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

fn rand_u64() -> u64 {
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).ok();
    u64::from_le_bytes(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_get_a_scheme_and_lose_trailing_slashes() {
        assert_eq!(normalise_url(" photos.example.net/ "), "https://photos.example.net");
        assert_eq!(normalise_url("http://192.168.1.2:2283//"), "http://192.168.1.2:2283");
    }

    #[test]
    fn a_rejected_field_is_named_in_the_message() {
        let body = r#"{"message":"Validation failed","errors":[{"code":"invalid_type","path":["duration"],"message":"Invalid input: expected number, received NaN"}]}"#;
        assert_eq!(server_message(body), "Validation failed (duration: Invalid input: expected number, received NaN)");
        assert_eq!(server_message(r#"{"message":"Not found"}"#), "Not found");
        assert_eq!(server_message("Bad Gateway"), "Bad Gateway");
    }

    #[test]
    fn durations_and_dates_use_immich_formats() {
        assert_eq!(duration(3_723_004, 2), "1:02:03.004", "Immich 1 and 2 take text");
        assert_eq!(duration(3_723_004, 3), "3723004", "Immich 3 takes whole milliseconds");
        let d = DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().with_timezone(&Utc);
        assert_eq!(iso(d), "2019-08-03T10:20:30.000Z");
    }

    #[test]
    fn remote_assets_read_the_fields_the_app_uses() {
        let v = json!({
            "id": "a1", "originalFileName": "IMG_1.HEIC", "type": "IMAGE", "isFavorite": true,
            "fileCreatedAt": "2019-08-03T10:20:30.000Z", "fileModifiedAt": "2019-08-04T00:00:00.000Z",
            "localDateTime": "2019-08-03T12:20:30.000Z", "checksum": "abc=", "visibility": "timeline",
            "exifInfo": { "latitude": 9.9, "longitude": -84.1, "description": " ", "fileSizeInByte": 42 }
        });
        let a = RemoteAsset::from_json(&v).unwrap();
        assert_eq!(a.kind, Kind::Photo);
        assert!(a.favorite);
        assert_eq!(a.size, 42);
        assert_eq!(a.location, Some(Location { latitude: 9.9, longitude: -84.1 }));
        assert_eq!(a.description, None);
        assert_eq!(a.taken.to_rfc3339(), "2019-08-03T10:20:30+00:00");
    }
}
