//! Against the throwaway test server named in `scripts/hosts.env` (never a real server). Skipped when that file is
//! missing, so the tests still pass on a machine without the test server.

use chrono::{TimeZone, Utc};
use gs_core::asset::{Asset, Kind, Origin};
use gs_core::immich::Server;
use std::path::{Path, PathBuf};

pub struct TestServer {
    pub url: String,
    pub email: String,
    pub password: String,
}

pub fn test_server() -> Option<TestServer> {
    let env = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/hosts.env");
    let text = std::fs::read_to_string(env).ok()?;
    let get = |k: &str| {
        text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string())
    };
    Some(TestServer { url: get("IMMICH_TEST_URL")?, email: get("IMMICH_TEST_EMAIL")?, password: get("IMMICH_TEST_PASSWORD")? })
}

/// A copy of the fixture JPEG with random bytes after its end, so the server has never seen it.
pub fn unique_jpeg(dir: &Path, name: &str) -> PathBuf {
    let mut bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.jpg")).unwrap();
    let mut extra = [0u8; 16];
    getrandom::fill(&mut extra).unwrap();
    bytes.extend_from_slice(&extra);
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn asset_for(path: &Path) -> Asset {
    let size = std::fs::metadata(path).unwrap().len();
    Asset {
        origin: Origin::File(path.to_path_buf()),
        filename: path.file_name().unwrap().to_string_lossy().into(),
        relative: path.file_name().unwrap().to_string_lossy().into(),
        kind: Kind::Photo,
        size,
        modified: Utc.with_ymd_and_hms(2020, 1, 2, 3, 4, 5).unwrap(),
        taken: Some(Utc.with_ymd_and_hms(2019, 8, 3, 10, 20, 30).unwrap()),
        location: None,
        description: None,
        favorite: true,
        albums: vec![],
        sidecar: None,
        live_video: None,
        is_live_video: false,
        inside_date: None,
        duration_ms: None,
        archived: false,
    }
}

fn sha1_hex(path: &Path) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(std::fs::read(path).unwrap());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn signs_in_uploads_finds_duplicates_files_albums_and_downloads() {
    let Some(t) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut s = Server::connect(&t.url, false).expect("server answers");
    assert!(s.version.major >= 1);
    assert_eq!(s.login(&t.email, "wrong-password").unwrap_err(), "Wrong email or password.");
    s.login(&t.email, &t.password).expect("signs in");
    assert_eq!(s.me().unwrap().1, t.email);
    let types = s.media_types().unwrap();
    assert_eq!(types.kind(".jpg"), Some(Kind::Photo));
    assert_eq!(types.kind(".mov"), Some(Kind::Video));

    let dir = tempfile::tempdir().unwrap();
    let path = unique_jpeg(dir.path(), "gs-live.jpg");
    let sum = sha1_hex(&path);
    let before = s.bulk_check(&[("one".into(), sum.clone())]).unwrap();
    assert_eq!(before[0].existing, None, "new file is not on the server yet");

    let a = asset_for(&path);
    let up = s.upload(&a, &path, None, None).expect("uploads");
    assert!(!up.duplicate);
    let again = s.upload(&a, &path, None, None).unwrap();
    assert!(again.duplicate, "same bytes twice is a duplicate");
    assert_eq!(again.id, up.id);
    let after = s.bulk_check(&[("one".into(), sum)]).unwrap();
    assert_eq!(after[0].existing.as_deref(), Some(up.id.as_str()));

    let album = s.create_album("Gallery Syncher live test").unwrap();
    s.add_to_album(&album, std::slice::from_ref(&up.id)).unwrap();
    let listed = s.assets(Some(&album)).unwrap();
    let mine = listed.iter().find(|r| r.id == up.id).expect("listed in its album");
    assert!(mine.favorite, "favourite flag kept");
    assert_eq!(mine.filename, "gs-live.jpg");

    let mut bytes = Vec::new();
    s.download(&up.id, &mut bytes, None).unwrap();
    assert_eq!(bytes, std::fs::read(&path).unwrap(), "original comes back byte for byte");
}

/// Bug: Immich 3 refused every video with 400, since `duration` must be whole milliseconds there (older servers take
/// "H:MM:SS.fff"). A video with its length must upload.
#[test]
fn a_video_with_its_length_uploads() {
    let Some(t) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut s = Server::connect(&t.url, false).expect("server answers");
    s.login(&t.email, &t.password).expect("signs in");
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sample.mp4")).unwrap();
    let mut extra = [0u8; 16];
    getrandom::fill(&mut extra).unwrap();
    bytes.extend_from_slice(&extra);
    let p = dir.path().join("CLIP_1.mp4");
    std::fs::write(&p, bytes).unwrap();
    let mut a = asset_for(&p);
    a.kind = Kind::Video;
    a.duration_ms = Some(1000);
    let up = s.upload(&a, &p, None, None).expect("the server takes the video");
    assert!(!up.duplicate);
}

#[test]
fn an_uploaded_photo_gets_its_preview_from_the_servers_thumbnail() {
    let Some(t) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let mut s = Server::connect(&t.url, false).expect("server answers");
    s.login(&t.email, &t.password).expect("signs in");
    let dir = tempfile::tempdir().unwrap();
    let path = unique_jpeg(dir.path(), "gs-live-preview.jpg");
    let asset = asset_for(&path);
    let dest = gs_core::immich_route::ImmichDestination { server: s.clone(), scratch: dir.path().join("sidecars") };
    use gs_core::transfer::Destination;
    let id = dest.put(&asset, &path, None, &std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0))).unwrap().id;
    let on_server = Asset { origin: Origin::Immich(id), ..asset };
    // The server makes its thumbnail in the background, a moment after the upload.
    let start = std::time::Instant::now();
    let picture = loop {
        if let Some(p) = gs_core::thumb::picture(&on_server, Some(&s)) {
            break p;
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(90), "no thumbnail from the server");
        std::thread::sleep(std::time::Duration::from_secs(2));
    };
    assert!(picture.width > 0 && picture.width <= gs_core::thumb::SIDE && picture.height <= gs_core::thumb::SIDE);
}
