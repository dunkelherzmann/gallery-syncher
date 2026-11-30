//! Drives the window without opening one: draws it off screen as on a Mac, clicks through it by its accessibility
//! labels, and compares each picture with the snapshot kept in `app/tests/snapshots` (UPDATE_SNAPSHOTS=true accepts a
//! change). Copies also go to `target/pictures/` for a look. Every test keeps its data in a folder of its own, never
//! in the app's real one. The live test uses the throwaway test server from `scripts/hosts.env`.

#[path = "../../core/tests/common/repository.rs"]
mod repository;

use egui_kittest::{kittest::NodeT, kittest::Queryable, Harness};
use gallery_syncher::ui::{AppState, Check, Command, DestKind, Dialog, GoogleSheet, Phase, ServerState, SourceKind, Work};
use gs_core::asset::{Asset, Kind, Origin};
use gs_core::store::{DataDir, SavedServer, Secrets};
use gs_core::transfer::{Item, Job, Status};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

type H<'a> = Harness<'a, Option<AppState>>;

const THEMES: [(egui::Theme, &str); 2] = [(egui::Theme::Light, "light"), (egui::Theme::Dark, "dark")];

fn window<'a>(theme: egui::Theme, data: PathBuf, prepare: impl Fn(&mut AppState) + 'a) -> H<'a> {
    Harness::builder().with_size([1000.0, 640.0]).with_pixels_per_point(2.0).with_step_dt(1.0 / 60.0).with_max_steps(12).with_theme(theme).with_os(egui::os::OperatingSystem::from_target_os()).wgpu().build_ui_state(
        move |ui, state: &mut Option<AppState>| {
            // The window fills the whole picture, as it fills the real window (the harness's own frame left out).
            let ctx = ui.ctx().clone();
            let mut root = egui::Ui::new(ctx.clone(), egui::Id::unique("window"), egui::UiBuilder::new().max_rect(ctx.content_rect()));
            state
                .get_or_insert_with(|| {
                    let mut s = AppState::new(&ctx, DataDir { root: data.clone() });
                    s.load();
                    prepare(&mut s);
                    s
                })
                .draw(&mut root);
        },
        None,
    )
}

/// The home folder the window sees: a fixed folder of the tests' own, so paths show as `~/…` and are the same every
/// run. Set once for every test in this file (they share it), never the real one.
fn home() -> PathBuf {
    static HOME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let h = std::env::temp_dir().join("gs-window");
        std::env::set_var("HOME", &h);
        // Google is always the stand-in here, and no browser ever opens.
        std::env::set_var("GALLERY_SYNCHER_GOOGLE_URL", stand_in_google());
        std::env::set_var("GALLERY_SYNCHER_NO_BROWSER", "1");
        h
    })
    .clone()
}

/// What the stand-in Google was asked, every request in full.
static GOOGLE_SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// A stand-in for Google's sign-in service, for every test in this file: a code becomes a refresh token of its own
/// (`rt-1`, `rt-2`, …) that Google says ends in 7 days, the refresh token `dead` is refused as ended, and revoking
/// answers yes.
fn stand_in_google() -> String {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut made = 0;
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let mut got = Vec::new();
            let mut buf = [0u8; 65536];
            loop {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let t = String::from_utf8_lossy(&got).to_string();
                if let Some(end) = t.find("\r\n\r\n") {
                    let len: usize = t[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let req = String::from_utf8_lossy(&got).to_string();
            let (status, reply) = if req.starts_with("POST /token") && req.contains("grant_type=authorization_code") {
                made += 1;
                ("200 OK", format!(r#"{{"access_token":"at","expires_in":3599,"refresh_token":"rt-{made}","refresh_token_expires_in":604799}}"#))
            } else if req.starts_with("POST /token") && req.contains("refresh_token=dead") {
                ("400 Bad Request", r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#.to_string())
            } else if req.starts_with("POST /token") {
                ("200 OK", r#"{"access_token":"at","expires_in":3599}"#.to_string())
            } else {
                ("200 OK", "{}".to_string())
            };
            GOOGLE_SEEN.lock().unwrap().push(req);
            let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        }
    });
    url
}

/// A folder of the test's own under that home.
fn folder(name: &str) -> PathBuf {
    let d = home().join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn st<'h>(h: &'h H<'_>) -> &'h AppState {
    h.state().as_ref().unwrap()
}

fn st_mut<'h>(h: &'h mut H<'_>) -> &'h mut AppState {
    h.state_mut().as_mut().unwrap()
}

/// Steps the window (in real time, so other threads get on) until `done` holds.
fn wait(h: &mut H<'_>, what: &str, done: impl Fn(&AppState) -> bool) {
    let start = Instant::now();
    loop {
        h.step();
        if done(st(h)) {
            h.run_ok();
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "waited too long for {what}; phase {:?}; dialog {:?}", st(h).phase, st(h).dialog);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Saves the picture for a look and checks it against its snapshot.
fn picture(h: &mut H<'_>, name: &str) {
    look(h, name);
    h.snapshot_options(name, &egui_kittest::SnapshotOptions::new().output_path(snapshots()));
}

/// Each system keeps its own snapshots, drawn with its own fonts and colours: the Mac's in `tests/snapshots`, the
/// others' in `tests/snapshots-<system>` (`snapshots-linux`, `snapshots-windows`).
fn snapshots() -> PathBuf {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    if cfg!(target_os = "macos") { tests.join("snapshots") } else { tests.join(format!("snapshots-{}", std::env::consts::OS)) }
}

/// A picture for a look only, for states that depend on the test server.
fn look(h: &mut H<'_>, name: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/pictures");
    std::fs::create_dir_all(&dir).unwrap();
    h.render().expect("drawing off screen").save(dir.join(format!("{name}.png"))).unwrap();
}

fn shows(h: &H<'_>, text: &str) {
    assert!(h.query_all_by_label(text).count() > 0, "\"{text}\" is not shown");
}

/// Shows the hover text of the control labelled `label` (egui waits a moment before showing it). The pointer rests
/// at the control's lower right corner, so it doesn't hide the control.
fn hover(h: &mut H<'_>, label: &str) {
    let r = h.get_by_label_contains(label).rect();
    h.hover_at(r.right_bottom() - egui::vec2(3.0, 3.0));
    h.run_steps(50);
}

/// Shows a list row's hover text, the pointer resting in the middle of the row as in the mockup.
fn hover_row(h: &mut H<'_>, label: &str) {
    let r = h.get_by_label_contains(label).rect();
    h.hover_at(egui::pos2(r.center().x, r.bottom() - 4.0));
    h.run_steps(50);
    // The preview loads on its own thread: wait for it, so the picture is the same every run.
    let start = Instant::now();
    loop {
        let ctx = h.ctx.clone();
        if st_mut(h).thumbs.settled(&ctx) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "waited too long for the preview of {label}");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.run_steps(5);
}

/// Takes the pointer off the window, for pictures that aren't about hovering.
fn away(h: &mut H<'_>) {
    h.event(egui::Event::PointerGone);
    h.run_ok();
}

/// Focuses a field, then types into it.
fn type_into(h: &mut H<'_>, role: egui::Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).focus();
    h.run_ok();
    h.get_by_role_and_label(role, label).type_text(text);
    h.run_ok();
}

/// A copy of the fixture JPEG with its own random tail, so no server has seen it.
/// Writes a file dated 3 Aug 2019 10:20:30 UTC, so the list's Date column is the same every run.
fn put(p: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, bytes).unwrap();
    let when = std::time::UNIX_EPOCH + Duration::from_secs(1_564_827_630);
    std::fs::File::options().write(true).open(p).unwrap().set_modified(when).unwrap();
}

/// The sample photo with EXIF's DateTimeOriginal 3 Aug 2019 10:20:30 put in (an APP1 segment after the start mark),
/// and a few random bytes at the end so each copy is a file of its own.
fn jpeg(dir: &Path, name: &str) -> PathBuf {
    let sample = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/sample.jpg")).unwrap();
    // A big-endian TIFF with one IFD entry: DateTimeOriginal, 20 ASCII bytes at offset 26.
    let mut tiff = b"MM\0*".to_vec();
    tiff.extend(8u32.to_be_bytes());
    tiff.extend(1u16.to_be_bytes());
    tiff.extend(0x9003u16.to_be_bytes());
    tiff.extend(2u16.to_be_bytes());
    tiff.extend(20u32.to_be_bytes());
    tiff.extend(26u32.to_be_bytes());
    tiff.extend(0u32.to_be_bytes());
    tiff.extend(b"2019:08:03 10:20:30\0");
    let mut bytes = sample[..2].to_vec();
    bytes.extend([0xFF, 0xE1]);
    bytes.extend(((tiff.len() + 8) as u16).to_be_bytes());
    bytes.extend(b"Exif\0\0");
    bytes.extend(tiff);
    bytes.extend(&sample[2..]);
    let mut extra = [0u8; 16];
    getrandom::fill(&mut extra).unwrap();
    bytes.extend_from_slice(&extra);
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn the_first_run_invites_to_choose_a_source() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("first-run-{mode}"));
        let mut h = window(theme, d, |_| {});
        h.run_ok();
        shows(&h, "Server: Not signed in");
        shows(&h, "Choose a source, or drop files or folders here");
        shows(&h, "Nothing to transfer yet");
        shows(&h, "Photos: —");
        shows(&h, "All 0");
        picture(&mut h, &format!("first-run-{mode}"));
        hover(&mut h, "Keep on Top");
        picture(&mut h, &format!("hover-pin-{mode}"));
        h.get_by_label("Keep on Top").click();
        h.run_ok();
        hover(&mut h, "Main Menu");
        picture(&mut h, &format!("pinned-hover-menu-{mode}"));
        h.get_by_label("Keep on Top").click();
        h.run_ok();
        hover(&mut h, "Server: Not signed in");
        picture(&mut h, &format!("hover-server-{mode}"));
        h.get_by_label("Main Menu").click();
        h.run_ok();
        h.get_by_label_contains("Transfer").hover();
        h.run_ok();
        picture(&mut h, &format!("main-menu-{mode}"));
        h.get_by_label_contains("Edit").hover();
        h.run_ok();
        picture(&mut h, &format!("edit-menu-{mode}"));
        h.get_by_label_contains("View").hover();
        h.run_ok();
        picture(&mut h, &format!("view-menu-{mode}"));
        h.key_press(egui::Key::Escape);
        h.run_ok();
        h.get_by_label("Server: Not signed in").click();
        h.run_ok();
        picture(&mut h, &format!("server-menu-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn a_folder_goes_to_another_folder_through_the_window() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("folder-{mode}"));
        let src = d.join("Family");
        jpeg(&src.join("2019"), "IMG_3998.JPG");
        jpeg(&src, "IMG_4019.JPG");
        put(&src.join("IMG_4021.MOV"), b"not really a movie");
        let out = d.join("Copy");
        let (s2, o2) = (src.clone(), out.clone());
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from = SourceKind::Folder;
            s.settings.from_folder = Some(s2.clone());
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(o2.clone());
        });
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "Photos: 2");
        shows(&h, "Videos: 1");
        shows(&h, "To transfer: 3");
        shows(&h, "Ready · 3 to transfer");
        // Leave everything out, then put it back.
        h.get_by_label("Deselect All").click();
        h.run_ok();
        shows(&h, "To transfer: 0");
        h.get_by_label("Select All").click();
        h.run_ok();
        hover(&mut h, "Start");
        picture(&mut h, &format!("ready-{mode}"));
        h.get_by_label("Start").click();
        wait(&mut h, "the transfer", |s| matches!(s.phase, Phase::Finished(_)));
        assert_eq!(st(&h).phase, Phase::Finished(None));
        shows(&h, "Finished · 3 of 3 done");
        shows(&h, "Done 3");
        assert!(out.join("2019/IMG_3998.JPG").is_file() && out.join("IMG_4019.JPG").is_file() && out.join("IMG_4021.MOV").is_file());
        // The path is in the row's hover text, the name in the list.
        hover_row(&mut h, "IMG_3998.JPG, 1.3 KB");
        picture(&mut h, &format!("finished-{mode}"));
        // Find narrows the list.
        st_mut(&mut h).find = "4019".into();
        h.run_ok();
        assert_eq!(h.query_all_by_label_contains("Transfer IMG_").count(), 1, "one row");
        // A second scan finds everything already there.
        st_mut(&mut h).find.clear();
        st_mut(&mut h).rescan = true;
        wait(&mut h, "the second scan", |s| s.phase == Phase::Ready);
        shows(&h, "Already there: 3");
        shows(&h, "Nothing to transfer: the destination has everything");
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn google_drive_is_in_the_to_list_and_sends_to_the_syncher_folder() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("drive-{mode}"));
        let src = d.join("Family");
        jpeg(&src, "IMG_4019.JPG");
        let data = DataDir { root: d.join("data") };
        data.save("admin-test", &gs_core::store::Secrets::default()).unwrap();
        let s2 = src.clone();
        let mut h = window(theme, d.join("data"), move |s| {
            s.vault = Some(("admin-test".into(), gs_core::store::Secrets::default()));
            s.dialog = Dialog::None;
            s.server_state = ServerState::NoServer;
            s.settings.from = SourceKind::Folder;
            s.settings.from_folder = Some(s2.clone());
            s.settings.to = DestKind::Drive;
            s.rescan = true;
        });
        wait(&mut h, "the reason Google can't be used", |s| matches!(&s.phase, Phase::Idle(Some(e)) if e == "Sign in to Google to start"));
        shows(&h, "Not signed in to Google. Sign in to send to Google Drive.");
        shows(&h, "Syncher folder, a folder per album");
        assert!(h.get_by_label("Start").accesskit_node().is_disabled());
        away(&mut h);
        picture(&mut h, &format!("to-drive-signed-out-{mode}"));
        hover(&mut h, "Sign In…");
        shows(&h, "Open Google Account… to import your client or sign in.");
        picture(&mut h, &format!("to-drive-signed-out-hover-{mode}"));
        // Signed in: Drive has no Syncher yet, so everything is to transfer.
        let mut on_disk = data.open("admin-test").unwrap();
        on_disk.google = Some(gs_core::store::GoogleAccount { client_id: "c".into(), client_secret: "s".into(), refresh_token: "r".into(), ..Default::default() });
        data.save("admin-test", &on_disk).unwrap();
        st_mut(&mut h).rescan = true;
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "To transfer: 1");
        assert!(GOOGLE_SEEN.lock().unwrap().iter().any(|r| r.starts_with("GET /drive/v3/files?q=appProperties")), "Drive was asked for Syncher");
        hover(&mut h, "Syncher folder, a folder per album");
        shows(&h, "Files go into the folder Syncher at the top of your Google Drive, each in a folder named after its first album; files in no album go into Syncher itself.");
        picture(&mut h, &format!("to-drive-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn google_photos_is_in_the_to_list_and_says_when_google_isnt_signed_in() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("google-{mode}"));
        let src = d.join("Family");
        jpeg(&src, "IMG_4019.JPG");
        let data = DataDir { root: d.join("data") };
        data.save("admin-test", &gs_core::store::Secrets::default()).unwrap();
        let s2 = src.clone();
        let mut h = window(theme, d.join("data"), move |s| {
            s.vault = Some(("admin-test".into(), gs_core::store::Secrets::default()));
            // Unlocked, with no Immich server: the window as it is after typing the password.
            s.dialog = Dialog::None;
            s.server_state = ServerState::NoServer;
            s.settings.from = SourceKind::Folder;
            s.settings.from_folder = Some(s2.clone());
            s.settings.to = DestKind::Google;
            s.rescan = true;
        });
        wait(&mut h, "the reason Google can't be used", |s| matches!(&s.phase, Phase::Idle(Some(e)) if e == "Sign in to Google to start"));
        // The notice line says so, with Sign In… opening the Google Account sheet; nothing is scanned.
        shows(&h, "Not signed in to Google. Sign in to send to Google Photos.");
        shows(&h, "Not signed in to Google");
        shows(&h, "Photos: —");
        assert!(h.get_by_label("Start").accesskit_node().is_disabled());
        assert_eq!(h.query_all_by_label_contains("Google Photos can't receive favourites").count(), 0, "said once signed in");
        away(&mut h);
        picture(&mut h, &format!("to-google-signed-out-{mode}"));
        hover(&mut h, "Sign In…");
        shows(&h, "Open Google Account… to import your client or sign in.");
        picture(&mut h, &format!("to-google-signed-out-hover-{mode}"));
        h.get_by_label("Sign In…").click();
        h.run_ok();
        assert!(matches!(st(&h).dialog, Dialog::GoogleAccount(_)), "{:?}", st(&h).dialog);
        h.get_by_label("Done").click();
        h.run_ok();
        assert_eq!(st(&h).dialog, Dialog::None);
        // Signed in on the command line since the vault was unlocked: the window finds it on disk.
        let mut on_disk = data.open("admin-test").unwrap();
        on_disk.google = Some(gs_core::store::GoogleAccount { client_id: "c".into(), client_secret: "s".into(), refresh_token: "r".into(), ..Default::default() });
        data.save("admin-test", &on_disk).unwrap();
        st_mut(&mut h).rescan = true;
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "To transfer: 1");
        shows(&h, "Google Photos can't receive favourites.");
        away(&mut h);
        picture(&mut h, &format!("to-google-{mode}"));
        // The album pop-up's hover text, then the pop-up open with its one-album field.
        // The pickers in order: From, To, then the album pop-up.
        let r = h.query_all_by_role(egui::Role::ComboBox).nth(2).expect("the album pop-up").rect();
        h.hover_at(r.right_bottom() - egui::vec2(3.0, 3.0));
        h.run_steps(50);
        picture(&mut h, &format!("google-album-hover-{mode}"));
        h.query_all_by_role(egui::Role::ComboBox).nth(2).expect("the album pop-up").click();
        h.run_ok();
        shows(&h, "Or one album for everything:");
        away(&mut h);
        picture(&mut h, &format!("google-album-menu-{mode}"));
        h.key_press(egui::Key::Escape);
        h.run_ok();
        // The To picker is the second one.
        h.query_all_by_role(egui::Role::ComboBox).nth(1).expect("the To picker").click();
        h.run_ok();
        shows(&h, "Google Photos");
        away(&mut h);
        picture(&mut h, &format!("to-list-google-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn a_google_takeout_archive_goes_to_a_folder_with_a_note_for_files_it_cannot_match() {
    use std::io::Write;
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("takeout-{mode}"));
        let zip_path = d.join("takeout-20261128T000000Z-001.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        let photo = |name: &str| std::fs::read(jpeg(&d.join("src"), name)).unwrap();
        let json = |title: &str| format!(r#"{{"title":"{title}","photoTakenTime":{{"timestamp":"1625422323"}},"favorited":true}}"#).into_bytes();
        for (name, bytes) in [
            ("Takeout/Google Photos/Photos from 2021/IMG_20210704_181203.jpg".to_string(), photo("a.jpg")),
            ("Takeout/Google Photos/Photos from 2021/IMG_20210704_181203.jpg.supplemental-metadata.json".to_string(), json("IMG_20210704_181203.jpg")),
            ("Takeout/Google Photos/Summer trip/DSC01234.jpg".to_string(), photo("b.jpg")),
            ("Takeout/Google Photos/Summer trip/DSC01234.jpg.supplemental-metadata.json".to_string(), json("DSC01234.jpg")),
            ("Takeout/Google Photos/Summer trip/DSC01234-edited.jpg".to_string(), photo("c.jpg")),
            ("Takeout/Google Photos/Summer trip/metadata.json".to_string(), br#"{"title":"Summer trip"}"#.to_vec()),
            ("Takeout/Google Photos/Photos from 2022/IMG_0042.HEIC".to_string(), photo("d.jpg")),
        ] {
            z.start_file(name, opts).unwrap();
            z.write_all(&bytes).unwrap();
        }
        z.finish().unwrap();
        let out = d.join("Export");
        let (z2, o2) = (zip_path.clone(), out.clone());
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from = SourceKind::Takeout;
            s.settings.takeout = vec![z2.clone()];
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(o2.clone());
        });
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "1 archive");
        shows(&h, "Photos: 4");
        shows(&h, "1 file has no metadata match; it is listed under Waiting with its file dates.");
        picture(&mut h, &format!("takeout-{mode}"));
        h.get_by_label("Start").click();
        wait(&mut h, "the transfer", |s| matches!(s.phase, Phase::Finished(_)));
        assert_eq!(st(&h).phase, Phase::Finished(None));
        // The album's photo and its edited copy go into the album's folder, with the JSON's date.
        let edited = out.join("Summer trip/DSC01234-edited.jpg");
        let when = std::fs::metadata(&edited).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(when, 1625422323);
        assert!(std::fs::read_to_string(out.join("Summer trip/DSC01234.jpg.xmp")).unwrap().contains("xmp:Rating=\"5\""), "favourite kept");
        assert!(out.join("Photos from 2022/IMG_0042.HEIC").is_file());
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

fn asset(name: &str, dir: &str, kind: Kind, size: u64) -> Asset {
    let when: chrono::DateTime<chrono::Utc> = chrono::DateTime::parse_from_rfc3339("2019-08-03T10:20:30Z").unwrap().into();
    Asset {
        // Joined part by part, so the path has this system's own separators.
        origin: Origin::File(format!("Pictures/Family/{dir}{name}").split('/').fold(home(), |p, part| p.join(part))),
        filename: name.into(),
        relative: format!("{dir}{name}"),
        kind,
        size,
        modified: when,
        taken: Some(when),
        location: None,
        description: None,
        favorite: false,
        albums: vec![],
        sidecar: None,
        live_video: None,
        is_live_video: false,
        inside_date: Some(when.naive_utc()),
        duration_ms: None,
        archived: false,
    }
}

/// The approved main-window mockup's state: three uploading, one hashing, one failed, waiting and done rows.
fn running_work() -> Work {
    let row = |name: &str, dir: &str, kind, size, status| Item { asset: asset(name, dir, kind, size), selected: true, status, sha1: None, sent_as: None };
    let items = vec![
        row("IMG_4021.HEIC", "2019/", Kind::Photo, 3_100_000, Status::Active("Uploading".into(), 0.62)),
        row("IMG_4021.MOV", "2019/", Kind::Video, 2_400_000, Status::Active("Uploading".into(), 0.35)),
        row("VID_2024-06-02.mp4", "2024/", Kind::Video, 412_000_000, Status::Active("Uploading".into(), 0.08)),
        row("IMG_4022.HEIC", "2019/", Kind::Photo, 2_900_000, Status::Active("Hashing".into(), 0.0)),
        row("IMG_4019.JPG", "2019/", Kind::Photo, 4_800_000, Status::Done),
        row("IMG_3998.JPG", "2019/", Kind::Photo, 5_000_000, Status::Failed("Failed after 3 tries. The server answered 413: Request Entity Too Large".into())),
        row("IMG_3990.JPG", "2019/", Kind::Photo, 4_100_000, Status::AlreadyThere),
        row("IMG_4023.HEIC", "2019/", Kind::Photo, 3_000_000, Status::Waiting),
        row("IMG_4024.HEIC", "2019/", Kind::Photo, 3_000_000, Status::Waiting),
        row("IMG_4025.JPG", "2019/", Kind::Photo, 4_400_000, Status::Waiting),
    ];
    let job = Job::new(items);
    job.bytes.store(184_000_000, Ordering::Relaxed);
    Work { job, source: None, dest: None, started: (0, 8), reading: Default::default() }
}

fn frozen() -> Instant {
    static AT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *AT.get_or_init(Instant::now)
}

#[test]
fn a_running_transfer_shows_progress_a_failure_and_pauses() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("running-{mode}"));
        let src = home().join("Pictures").join("Family");
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from_folder = Some(src.clone());
            s.settings.to = DestKind::Immich;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            s.work = Some(running_work());
            s.phase = Phase::Running;
            // A clock held still: 184 MB in the last 10 seconds, whatever the test machine's pace.
            s.clock = frozen;
            let now = frozen();
            s.speed.extend([(now - Duration::from_secs(10), 0), (now, 184_000_000)]);
        });
        h.run_ok();
        shows(&h, "1 of 8");
        shows(&h, "Active 4");
        shows(&h, "Failed 1");
        hover_row(&mut h, "IMG_3998.JPG, 5.0 MB");
        picture(&mut h, &format!("running-{mode}"));
        h.get_by_label("Pause").click();
        h.run_ok();
        assert!(st(&h).work.as_ref().unwrap().job.paused.load(Ordering::Relaxed));
        shows(&h, "Paused · 1 of 8");
        hover(&mut h, "Resume");
        picture(&mut h, &format!("paused-{mode}"));
        h.get_by_label("Cancel").click();
        h.run_ok();
        assert!(st(&h).work.as_ref().unwrap().job.cancelled.load(Ordering::Relaxed));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// From iCloud Photos to Immich, scanned and ready (design/icloud-ready-*): the slot's text, the notice with its
/// option, Start as the default button. Made-up rows: the test never touches the Photos library.
#[test]
#[cfg(target_os = "macos")]
fn icloud_photos_to_immich_ready() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("icloud-{mode}"));
        let mut h = window(theme, d.join("data"), |s| {
            s.settings.from = SourceKind::Photos;
            s.settings.to = DestKind::Immich;
            // Windows: iCloud for Windows set up (its folder is never read here).
            s.icloud_check = || Ok(PathBuf::from("Photos"));
            // No record of past transfers: a rescan (the option below starts one) stops before reading Photos.
            s.state = None;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            let row = |name: &str, kind, size| Item { asset: asset(name, "", kind, size), selected: true, status: Status::Waiting, sha1: None, sent_as: None };
            let items = vec![
                row("IMG_0001.HEIC", Kind::Photo, 2_800_000),
                row("IMG_0002.HEIC", Kind::Photo, 3_000_000),
                row("IMG_0002.MOV", Kind::Video, 2_100_000),
                row("IMG_0003.JPG", Kind::Photo, 4_200_000),
                row("IMG_0005.MOV", Kind::Video, 96_000_000),
            ];
            s.work = Some(Work { job: Job::new(items), source: None, dest: None, started: (0, 0), reading: Default::default() });
            s.phase = Phase::Ready;
        });
        h.run_ok();
        shows(&h, "Ready · 5 to transfer");
        if cfg!(windows) {
            // iCloud for Windows' folder: no edited originals to offer.
            shows(&h, "iCloud for Windows folder");
            shows(&h, "Files kept only in iCloud are downloaded first.");
            assert_eq!(h.query_all_by_label("Also upload originals of edited photos").count(), 0);
            away(&mut h);
            picture(&mut h, &format!("icloud-ready-{mode}"));
            results.extend_harness(&mut h);
            continue;
        }
        shows(&h, "Photos library on this Mac");
        away(&mut h);
        picture(&mut h, &format!("icloud-ready-{mode}"));
        h.get_by_label("Also upload originals of edited photos").click();
        h.run_ok();
        assert!(st(&h).settings.edited_originals, "the option is remembered");
        assert!(st(&h).work.is_none(), "the rescan stopped before reading Photos");
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// Linux and Windows read iCloud Photos from Apple's export. Linux offers it in place of the Photos library and its
/// To list leaves out iCloud Photos, which it can't write into; Windows also keeps iCloud Photos, the iCloud for
/// Windows folder, both ways (spec 3.3).
#[test]
#[cfg(not(target_os = "macos"))]
fn apples_export_to_immich_ready() {
    assert!(SourceKind::ALL.contains(&SourceKind::AppleExport));
    assert_eq!(SourceKind::ALL.contains(&SourceKind::Photos), cfg!(windows));
    assert_eq!(DestKind::ALL.contains(&DestKind::Photos), cfg!(windows));
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("apple-export-{mode}"));
        let parts = vec![d.join("iCloud Photos Part 1 of 2.zip"), d.join("iCloud Photos Part 2 of 2.zip")];
        let mut h = window(theme, d.join("data"), |s| {
            s.settings.from = SourceKind::AppleExport;
            s.settings.apple_export = parts.clone();
            s.settings.to = DestKind::Immich;
            s.state = None;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            let row = |name: &str, kind, size| Item { asset: asset(name, "", kind, size), selected: true, status: Status::Waiting, sha1: None, sent_as: None };
            let items = vec![
                row("IMG_0001.HEIC", Kind::Photo, 2_800_000),
                row("IMG_0001.MOV", Kind::Video, 2_100_000),
                row("IMG_0002.JPG", Kind::Photo, 4_200_000),
                row("IMG_0003.HEIC", Kind::Photo, 3_000_000),
            ];
            s.work = Some(Work { job: Job::new(items), source: None, dest: None, started: (0, 0), reading: Default::default() });
            s.phase = Phase::Ready;
        });
        h.run_ok();
        shows(&h, "2 parts");
        shows(&h, "Ready · 4 to transfer");
        away(&mut h);
        picture(&mut h, &format!("apple-export-ready-{mode}"));
        // Linux's From and To lists, open: Apple Export in place of iCloud Photos, and no iCloud Photos to send to.
        // (Windows draws its own From list in `windows_from_list_and_icloud_not_set_up`.)
        let lists: &[(&str, &str)] = if cfg!(target_os = "linux") {
            &[("Where the photos and videos come from.", "from-list"), ("Where they go. For Immich, the server chosen at the top.", "to-list")]
        } else {
            &[]
        };
        for &(list, name) in lists {
            h.get_by_label(list).click();
            h.run_ok();
            away(&mut h);
            picture(&mut h, &format!("{name}-{mode}"));
            h.key_press(egui::Key::Escape);
            h.run_ok();
        }
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// A source halfway through its archives, as the Takeout mockup shows the footer while reading.
struct Reading;

impl gs_core::transfer::Source for Reading {
    fn describe(&self) -> String {
        "3 Takeout archives".into()
    }
    fn list(&self) -> Result<Vec<Asset>, String> {
        Ok(vec![])
    }
    fn progress(&self) -> Option<(String, String, f32)> {
        Some(("Reading archive 2 of 3 · takeout-002.zip".into(), "Matching photos with their JSON files".into(), 0.66))
    }
    fn sha1(&self, _: &Asset, _: &std::sync::Mutex<gs_core::state::State>) -> Option<String> {
        None
    }
    fn fetch(&self, _: &Asset, _: &Path, _: &std::sync::Arc<std::sync::atomic::AtomicU64>) -> Result<PathBuf, String> {
        Err("not here".into())
    }
}

#[test]
fn the_footer_says_which_archive_is_being_read() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("reading-{mode}"));
        let mut h = window(theme, d.join("data"), |s| {
            s.settings.from = SourceKind::Takeout;
            s.settings.takeout = vec!["/x/takeout-001.zip".into(), "/x/takeout-002.zip".into(), "/x/takeout-003.zip".into()];
            s.settings.to = DestKind::Immich;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            let reading: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<dyn gs_core::transfer::Source>>>> = Default::default();
            *reading.lock().unwrap() = Some(std::sync::Arc::new(Reading));
            s.work = Some(Work { job: Job::new(vec![]), source: None, dest: None, started: (0, 0), reading });
            s.phase = Phase::Reading;
        });
        h.run_ok();
        shows(&h, "Reading archive 2 of 3 · takeout-002.zip");
        shows(&h, "Matching photos with their JSON files");
        away(&mut h);
        picture(&mut h, &format!("takeout-reading-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn keep_on_top_and_appearance_are_remembered() {
    let d = folder("remembered");
    let mut h = window(egui::Theme::Light, d.clone(), |_| {});
    h.run_ok();
    h.get_by_label("Keep on Top").click();
    h.run_ok();
    assert!(st(&h).settings.keep_on_top);
    st_mut(&mut h).run(Command::Appear(gallery_syncher::ui::Appearance::Dark));
    let saved = std::fs::read_to_string(d.join("settings.json")).unwrap();
    assert!(saved.contains("\"keep_on_top\": true") && saved.contains("Dark"), "{saved}");
}

#[test]
fn the_sign_in_sheet_and_the_unlock_sheet() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("sheets-{mode}"));
        let mut h = window(theme, d.join("plain"), |_| {});
        h.run_ok();
        h.get_by_label("Server: Not signed in").click();
        h.run_ok();
        h.get_by_label_contains("Sign In…").click();
        h.run_ok();
        assert!(matches!(st(&h).dialog, Dialog::SignIn(_)));
        shows(&h, "Sign In to Immich");
        type_into(&mut h, egui::Role::TextInput, "Server URL", "https://photos.family.lan");
        away(&mut h);
        picture(&mut h, &format!("sign-in-{mode}"));
        // Nothing answers at the address: the line under it says so.
        if let Dialog::SignIn(f) = &mut st_mut(&mut h).dialog {
            f.url = "http://127.0.0.1:9".into();
        }
        h.get_by_role_and_label(egui::Role::TextInput, "Email").focus();
        h.run_ok();
        wait(&mut h, "the server check", |s| matches!(&s.dialog, Dialog::SignIn(f) if matches!(f.check, Check::Failed(_))));
        away(&mut h);
        picture(&mut h, &format!("sign-in-failed-{mode}"));
        // The sheet's Cancel is drawn after the footer's.
        h.get_all_by_label("Cancel").last().unwrap().click();
        h.run_ok();
        assert_eq!(st(&h).dialog, Dialog::None);
        results.extend_harness(&mut h);

        // With saved servers, the app asks for the Administrator Password at the start.
        let mut secrets = Secrets::default();
        secrets.save_server(SavedServer { name: "Home server".into(), url: "http://127.0.0.1:9".into(), email: "a@b.c".into(), token: "t".into(), trust_self_signed: false, cert_pin: None });
        let data = DataDir { root: d.join("vaulted") };
        data.save("admin pw", &secrets).unwrap();
        let mut h = window(theme, data.root.clone(), |_| {});
        h.run_ok();
        shows(&h, "Unlock Saved Servers");
        assert_eq!(st(&h).server_state, ServerState::Locked);
        st_mut(&mut h).dialog = Dialog::Password { creating: false, password: "nope".into(), again: String::new(), error: None, then: None };
        h.run_ok();
        h.get_by_label("Unlock").click();
        h.run_ok();
        shows(&h, "Wrong Administrator Password.");
        away(&mut h);
        picture(&mut h, &format!("unlock-{mode}"));
        st_mut(&mut h).dialog = Dialog::Password { creating: false, password: "admin pw".into(), again: String::new(), error: None, then: None };
        h.run_ok();
        h.get_by_label("Unlock").click();
        // Nothing answers at that address: the picker says so, and the saved servers stay open.
        wait(&mut h, "the connection", |s| matches!(s.server_state, ServerState::Lost(..)));
        assert!(st(&h).vault.is_some());
        shows(&h, "Server: Home server Not signed in");
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

fn saved(name: &str, url: &str, email: &str) -> SavedServer {
    SavedServer { name: name.into(), url: url.into(), email: email.into(), token: "t".into(), trust_self_signed: false, cert_pin: None }
}

#[test]
fn about_shows_the_version_this_was_built_as() {
    let d = folder("about-version");
    let mut h = window(egui::Theme::Light, d.join("data"), |s| s.dialog = Dialog::About);
    h.run_ok();
    shows(&h, &format!("Version {}", repository::version()));
}

/// The small sheets as Herbert approved them (design/unlock-*, choose-password-*, servers-*, settings-*, about-*,
/// help-*), each in both appearances.
#[test]
fn the_small_sheets_match_their_mockups() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("small-sheets-{mode}"));
        let mut h = window(theme, d.join("data"), |s| {
            let mut secrets = Secrets::default();
            secrets.save_server(saved("Family server", "https://photos.family.lan", "name@example.net"));
            secrets.save_server(saved("Test server", "http://192.168.1.40:2283", "test@example.net"));
            secrets.save_server(saved("Home server", "https://photos.home.lan", "name@example.net"));
            s.vault = Some(("admin pw".into(), secrets));
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            s.version = "0.1.12";
        });
        h.run_ok();
        // Choose an Administrator Password: Save dimmed until both fields are filled, the rule under the first.
        st_mut(&mut h).dialog = Dialog::Password { creating: true, password: String::new(), again: String::new(), error: None, then: None };
        h.run_ok();
        shows(&h, "Use at least 8 characters.");
        assert!(h.get_by_label("Save").accesskit_node().is_disabled(), "Save dimmed while empty");
        away(&mut h);
        picture(&mut h, &format!("choose-password-{mode}"));
        // The two passwords differ: the line under the second field.
        st_mut(&mut h).dialog = Dialog::Password { creating: true, password: "correct horse".into(), again: String::new(), error: Some("The two passwords differ.".into()), then: None };
        st_mut(&mut h).focus_second = true;
        h.run_ok();
        shows(&h, "The two passwords differ.");
        away(&mut h);
        picture(&mut h, &format!("choose-password-error-{mode}"));
        // Both fields filled: Save is the default button.
        st_mut(&mut h).dialog = Dialog::Password { creating: true, password: "correct horse".into(), again: "correct horse".into(), error: None, then: None };
        h.run_ok();
        assert!(!h.get_by_label("Save").accesskit_node().is_disabled());
        away(&mut h);
        picture(&mut h, &format!("choose-password-filled-{mode}"));
        // Servers: the one in use marked, Use dimmed on it; Sign Out's hover text.
        st_mut(&mut h).dialog = Dialog::Servers;
        h.run_ok();
        shows(&h, "In use");
        let r = h.get_all_by_label("Sign Out").nth(1).unwrap().rect();
        h.hover_at(r.right_bottom() - egui::vec2(3.0, 3.0));
        h.run_steps(50);
        picture(&mut h, &format!("servers-{mode}"));
        // Settings, About, Help.
        st_mut(&mut h).dialog = Dialog::Settings;
        h.run_ok();
        shows(&h, "As the System");
        shows(&h, "Saved servers, the record of past transfers, these settings.");
        away(&mut h);
        picture(&mut h, &format!("settings-{mode}"));
        st_mut(&mut h).dialog = Dialog::About;
        h.run_ok();
        shows(&h, "Gallery Syncher’s icon");
        away(&mut h);
        picture(&mut h, &format!("about-{mode}"));
        st_mut(&mut h).dialog = Dialog::Help;
        h.run_ok();
        shows(&h, "Your files are only ever copied: never changed or deleted, here or at the destination.");
        away(&mut h);
        picture(&mut h, &format!("help-{mode}"));
        // Servers with none saved.
        st_mut(&mut h).vault = Some(("admin pw".into(), Secrets::default()));
        st_mut(&mut h).server_state = ServerState::NoServer;
        st_mut(&mut h).dialog = Dialog::Servers;
        h.run_ok();
        shows(&h, "No saved servers yet.");
        away(&mut h);
        picture(&mut h, &format!("servers-empty-{mode}"));
        // Last, as it changes the appearance: a segment in Settings sets it.
        st_mut(&mut h).dialog = Dialog::Settings;
        h.run_ok();
        h.get_by_label("Dark").click();
        h.run_ok();
        assert_eq!(st(&h).settings.appearance, gallery_syncher::ui::Appearance::Dark);
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn cancelling_the_new_password_keeps_the_sign_in_for_this_run_only() {
    let d = folder("keep-for-run");
    let mut h = window(egui::Theme::Light, d.join("data"), |s| s.rescan = false);
    h.run_ok();
    let then = Some(saved("Home server", "http://127.0.0.1:9", "a@b.c"));
    st_mut(&mut h).dialog = Dialog::Password { creating: true, password: String::new(), again: String::new(), error: None, then };
    h.run_ok();
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run_ok();
    assert_eq!(st(&h).dialog, Dialog::None);
    assert_eq!(st(&h).vault.as_ref().unwrap().1.current().unwrap().name, "Home server", "kept for this run");
    assert!(!d.join("data/vault.bin").exists(), "nothing saved");
}

fn test_server() -> Option<(String, String, String)> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/hosts.env")).ok()?;
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
    Some((get("IMMICH_TEST_URL")?, get("IMMICH_TEST_EMAIL")?, get("IMMICH_TEST_PASSWORD")?))
}

#[test]
fn live_sign_in_and_upload_a_folder_through_the_window() {
    let Some((url, email, password)) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    for (theme, mode) in THEMES {
    let d = folder(&format!("live-{mode}"));
    let src = d.join("Family");
    for n in 0..4 {
        jpeg(&src.join("2019"), &format!("IMG_40{n:02}.JPG"));
    }
    let s2 = src.clone();
    let mut h = window(theme, d.join("data"), move |s| {
        s.settings.from = SourceKind::Folder;
        s.settings.from_folder = Some(s2.clone());
    });
    h.run_ok();
    shows(&h, "Sign in to an Immich server to use it.");
    st_mut(&mut h).run(Command::SignIn);
    h.run_ok();
    type_into(&mut h, egui::Role::TextInput, "Server URL", &url);
    h.get_by_role_and_label(egui::Role::TextInput, "Email").focus();
    h.run_ok();
    wait(&mut h, "the server check", |s| matches!(&s.dialog, Dialog::SignIn(f) if !matches!(f.check, Check::Checking | Check::NotYet)));
    type_into(&mut h, egui::Role::TextInput, "Email", &email);
    type_into(&mut h, egui::Role::PasswordInput, "Password", "wrong-password");
    // The Name was filled from the server's address; give it our own.
    if let Dialog::SignIn(f) = &mut st_mut(&mut h).dialog {
        assert_eq!(f.name, gallery_syncher::ui::host(&url));
        f.name = "Test server".into();
    }
    h.run_ok();
    h.get_by_label("Sign In").click();
    wait(&mut h, "the refused login", |s| matches!(&s.dialog, Dialog::SignIn(f) if f.error.is_some()));
    shows(&h, "Wrong email or password. Nothing was saved.");
    look(&mut h, &format!("sign-in-refused-{mode}"));
    if let Dialog::SignIn(f) = &mut st_mut(&mut h).dialog {
        f.password = password.clone();
    }
    h.run_ok();
    h.get_by_label("Sign In").click();
    wait(&mut h, "the password sheet", |s| matches!(s.dialog, Dialog::Password { creating: true, .. }));
    look(&mut h, &format!("choose-password-{mode}"));
    let then = match &st(&h).dialog {
        Dialog::Password { then, .. } => then.clone(),
        _ => None,
    };
    st_mut(&mut h).dialog = Dialog::Password { creating: true, password: "admin pw".into(), again: "admin pw".into(), error: None, then };
    h.run_ok();
    h.get_by_label("Save").click();
    wait(&mut h, "the scan against the server", |s| s.phase == Phase::Ready);
    shows(&h, "Server: Test server Signed in");
    shows(&h, "To transfer: 4");
    h.get_by_label("Start").click();
    wait(&mut h, "the upload", |s| matches!(s.phase, Phase::Finished(_)));
    assert_eq!(st(&h).phase, Phase::Finished(None));
    shows(&h, "Done 4");
    look(&mut h, &format!("uploaded-{mode}"));
    // The vault holds the sign-in, locked.
    assert_eq!(DataDir { root: d.join("data") }.open("admin pw").unwrap().current().unwrap().name, "Test server");
    }
}

#[test]
fn a_sheet_keeps_the_pointer_from_the_window_behind_it() {
    let d = folder("sheet-blocks");
    let mut h = window(egui::Theme::Light, d, |s| s.rescan = false);
    h.run_ok();
    let pin = h.get_by_label("Keep on Top").rect().center();
    let card = h.get_by_label("Already there: —").rect().center();
    st_mut(&mut h).dialog = Dialog::Help;
    h.run_ok();
    // A real pointer click (not an accessibility action), with press and release in frames of their own.
    h.hover_at(pin);
    h.run_ok();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: pin, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_ok();
    assert!(!st(&h).settings.keep_on_top, "a click on the backdrop doesn't reach the pin");
    assert_eq!(st(&h).dialog, Dialog::None, "it closes the sheet instead");
    st_mut(&mut h).dialog = Dialog::Help;
    h.run_ok();
    h.hover_at(card);
    h.run_steps(50);
    assert!(h.query_by_label("Files the destination already has; they are skipped.").is_none(), "no hover text from behind the sheet");
    h.hover_at(pin);
    h.run_steps(50);
    assert!(h.query_by_label_contains("Keep this window above other windows").is_none(), "nor from a button behind it");
    let field = h.get_by_label("No folder chosen").rect().center();
    h.hover_at(field);
    h.run_steps(50);
    assert_eq!(h.query_all_by_label("No folder chosen").count(), 1, "nor from a path field behind it");
}

/// Windows: from Immich to iCloud Photos, which is the iCloud for Windows folder there. The slot says so and the
/// notice line names what stays behind. Made-up rows; nothing is written.
#[cfg(windows)]
#[test]
fn immich_to_icloud_for_windows_names_what_stays_behind() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("icloud-windows-{mode}"));
        let mut h = window(theme, d.join("data"), |s| {
            s.settings.from = SourceKind::Immich;
            s.settings.to = DestKind::Photos;
            s.icloud_check = || Ok(PathBuf::from("Photos"));
            s.state = None;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            let row = |name: &str, kind, size, album: &str, favorite| {
                let mut a = asset(name, "", kind, size);
                a.albums = vec![album.to_string()];
                a.favorite = favorite;
                Item { asset: a, selected: true, status: Status::Waiting, sha1: None, sent_as: None }
            };
            let items = vec![
                row("IMG_0101.HEIC", Kind::Photo, 2_600_000, "Lisbon, May 2024", true),
                row("IMG_0102.HEIC", Kind::Photo, 3_100_000, "Lisbon, May 2024", false),
                row("IMG_0103.MOV", Kind::Video, 48_000_000, "Lisbon, May 2024", false),
            ];
            let dest = gs_core::icloud_folder::ICloudFolderDestination { root: d.join("iCloud Photos"), scratch: d.join("scratch") };
            s.work = Some(Work { job: Job::new(items), source: None, dest: Some(std::sync::Arc::new(dest)), started: (0, 0), reading: Default::default() });
            s.phase = Phase::Ready;
        });
        h.run_ok();
        shows(&h, "iCloud for Windows folder");
        shows(&h, "iCloud for Windows keeps only what is inside each file, so albums and favourites stay behind; they need the Mac.");
        away(&mut h);
        picture(&mut h, &format!("icloud-windows-to-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// Windows: the From list (iCloud Photos and Apple Export both there), and the window saying plainly that iCloud for
/// Windows isn't set up when iCloud Photos is chosen without it. The user folder is a test one.
#[cfg(windows)]
#[test]
fn windows_from_list_and_icloud_not_set_up() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("icloud-missing-{mode}"));
        let src = d.join("Pictures");
        std::fs::create_dir_all(&src).unwrap();
        put(&src.join("IMG_0001.jpg"), &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/sample.jpg")).unwrap());
        let mut h = window(theme, d.join("data"), move |s| {
            s.icloud_check = || gs_core::icloud_folder::check(Path::new(r"C:\Users\me\Pictures\iCloud Photos\Photos"));
            s.settings.from_folder = Some(src.clone());
            s.settings.to = DestKind::Photos;
            s.rescan = true;
        });
        wait(&mut h, "the reason iCloud can't be used", |s| matches!(&s.phase, Phase::Idle(Some(e)) if e == "iCloud for Windows isn't set up on this PC."));
        // The whole reason, with how to set it up, on the notice line.
        assert!(h.query_all_by_label_contains("Install iCloud for Windows from the Microsoft Store and turn on Photos.").count() > 0);
        away(&mut h);
        picture(&mut h, &format!("icloud-not-set-up-{mode}"));
        // The From picker: the first picker in the window (To is the second).
        h.query_all_by_role(egui::Role::ComboBox).next().expect("the From picker").click();
        h.run_ok();
        for k in ["iCloud Photos", "Apple Export", "Google Takeout", "Immich"] {
            shows(&h, k);
        }
        away(&mut h);
        picture(&mut h, &format!("from-list-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// A client file as Google Cloud gives it, written into `dir`.
fn client_file(dir: &Path, kind: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let f = dir.join(format!("client_secret_{kind}.json"));
    let text = format!(r#"{{"{kind}":{{"client_id":"204815550123-q7m3k2vd8rj5bn0e1ha6.apps.googleusercontent.com","project_id":"gallery-syncher","client_secret":"GOCSPX-never-shown","redirect_uris":["http://localhost"]}}}}"#);
    std::fs::write(&f, text).unwrap();
    f
}

/// A file dropped on the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// Drops a file on the window, as the Finder does.
fn drop_file(h: &mut H<'_>, file: &Path) {
    h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(file.to_path_buf())));
    h.run_ok();
}

/// Plays the browser: comes back to the sheet's loopback address with a code, as Google does after the consent page.
fn browser_comes_back(link: &str) {
    let param = |k: &str| link.split(['?', '&']).find_map(|kv| kv.strip_prefix(&format!("{k}="))).unwrap().to_string();
    let redirect = param("redirect_uri").replace("%3A", ":").replace("%2F", "/");
    let state = param("state");
    std::thread::spawn(move || {
        let _ = ureq::get(&format!("{redirect}/?state={state}&code=the-code")).call();
    });
}

/// The Google Account sheet (design/google-account-*), through every state with the stand-in Google: no client, a
/// wrong file, a client, waiting for the browser (Copy Link, Cancel), signed in with the Testing note, signed out
/// (the token revoked at Google), and a sign-in Google has ended.
#[test]
fn the_google_account_sheet_goes_through_its_states() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("google-account-{mode}"));
        let data = DataDir { root: d.join("data") };
        let mut secrets = Secrets::default();
        secrets.save_server(saved("Home server", "https://photos.home.lan", "name@example.net"));
        data.save("admin-test", &secrets).unwrap();
        let mut h = window(theme, data.root.clone(), move |s| {
            s.vault = Some(("admin-test".into(), secrets.clone()));
            s.dialog = Dialog::None;
            s.server_state = ServerState::SignedIn("Home server".into());
            s.rescan = false;
            s.version = "0.1.12";
        });
        h.run_ok();
        // ☰ → Google Account….
        h.get_by_label("Main Menu").click();
        h.run_ok();
        h.get_by_label_contains("Google Account…").click();
        h.run_ok();
        assert!(matches!(st(&h).dialog, Dialog::GoogleAccount(_)));
        shows(&h, "No client imported");
        shows(&h, "Import a client file first.");
        assert!(h.get_by_label("Sign In with Google…").accesskit_node().is_disabled(), "no client yet");
        hover(&mut h, "Setup Guide");
        shows(&h, "Open the step-by-step guide to making your Google Cloud client, in your browser.");
        picture(&mut h, &format!("google-account-none-{mode}"));
        // Setup Guide writes the guide as a web page and opens it (here no browser opens).
        h.get_by_label("Setup Guide").click();
        h.run_ok();
        let guide = std::fs::read_to_string(data.scratch().join("google-cloud-setup.html")).expect("the guide as a web page");
        assert!(guide.contains("<h2>6. Create the Desktop client and download it</h2>"));
        // A Web application client, dropped on the sheet: the error line, nothing saved.
        drop_file(&mut h, &client_file(&d.join("web"), "web"));
        shows(&h, "This is a \"Web application\" client. Import a Desktop app client (step 6 of the guide).");
        assert!(data.open("admin-test").unwrap().google_client.is_none());
        away(&mut h);
        picture(&mut h, &format!("google-account-wrong-file-{mode}"));
        // The Desktop client: project and client ID shortened in the middle, never the secret.
        drop_file(&mut h, &client_file(&d.join("desktop"), "installed"));
        shows(&h, "Client ID 204815550123-q7m3…googleusercontent.com");
        assert_eq!(h.query_all_by_label_contains("Web application").count(), 0, "the error line goes at the next import");
        assert_eq!(h.query_all_by_label_contains("GOCSPX").count(), 0, "the secret is never shown");
        let on_disk = data.open("admin-test").unwrap();
        assert_eq!(on_disk.google_client.unwrap().project_id, "gallery-syncher");
        assert_eq!(on_disk.servers.len(), 1, "the servers are kept");
        shows(&h, "You sign in on Google's own page, in your browser.");
        away(&mut h);
        picture(&mut h, &format!("google-account-client-{mode}"));
        // Sign In with Google…: waiting for the browser, Replace Client File… dimmed.
        h.get_by_label("Sign In with Google…").click();
        h.run_ok();
        shows(&h, "Waiting for the browser…");
        assert!(h.get_by_label("Replace Client File…").accesskit_node().is_disabled());
        let link = st(&h).google_link().expect("the sign-in address");
        assert!(link.contains("code_challenge_method=S256"));
        away(&mut h);
        picture(&mut h, &format!("google-account-waiting-{mode}"));
        // Copy Link copies the sign-in address; Cancel stops waiting, nothing saved.
        h.get_by_label("Copy Link").click();
        // The frame that takes the click is the one that copies.
        h.step();
        let copied = h.output().platform_output.commands.iter().any(|c| matches!(c, egui::OutputCommand::CopyText(t) if *t == link));
        assert!(copied, "the address is on the clipboard");
        h.run_ok();
        h.get_all_by_label("Cancel").last().unwrap().click();
        h.run_ok();
        assert!(st(&h).google_link().is_none());
        shows(&h, "Not signed in");
        assert!(data.open("admin-test").unwrap().google.is_none());
        // Again, and the browser comes back: signed in, with when Google ends it.
        h.get_by_label("Sign In with Google…").click();
        h.run_ok();
        browser_comes_back(&st(&h).google_link().unwrap());
        wait(&mut h, "the sign-in", |s| s.google_link().is_none());
        shows(&h, "Signed in to Google");
        let account = data.open("admin-test").unwrap().google.expect("the sign-in is in the vault");
        let week = chrono::Utc::now().timestamp() + 604799;
        assert!((account.ends_at.unwrap() - week).abs() < 30, "Google said when it ends");
        assert_eq!(data.open("admin-test").unwrap().servers.len(), 1);
        // A fixed end for the pictures: noon UTC on 6 December 2026.
        let fixed = 1796558400;
        let after = data.save_google("admin-test", |s| s.google.as_mut().unwrap().ends_at = Some(fixed)).unwrap();
        st_mut(&mut h).vault.as_mut().unwrap().1.google = after.google;
        h.run_ok();
        shows(&h, "Your client is in Testing, so Google ends this sign-in after 7 days (on 6 December). Publishing it in Google Cloud stops that; the guide shows how.");
        shows(&h, "Adds photos and videos to Google Photos, in albums it makes");
        shows(&h, "Saves files in its own Syncher folder in Google Drive");
        hover(&mut h, "Sign Out");
        shows(&h, "Sign out here and cancel the app's access at Google. Nothing is deleted.");
        picture(&mut h, &format!("google-account-signed-in-{mode}"));
        let r = h.get_by_label_contains("Reads your Takeout archives in Google Drive").rect();
        h.hover_at(egui::pos2(r.right() + 4.0, r.center().y));
        h.run_steps(50);
        shows(&h, "What the app can do. In Google Photos it sees only what it added; in Drive it can read your files, looks only for Takeout archives, and changes only what it made.");
        picture(&mut h, &format!("google-account-row-hover-{mode}"));
        // Sign Out: forgotten here, revoked at Google; the client stays.
        h.get_by_label("Sign Out").click();
        h.run_ok();
        assert!(data.open("admin-test").unwrap().google.is_none());
        assert!(data.open("admin-test").unwrap().google_client.is_some());
        let token = format!("token={}", account.refresh_token);
        wait(&mut h, "the revoke at Google", |_| GOOGLE_SEEN.lock().unwrap().iter().any(|r| r.starts_with("POST /revoke") && r.ends_with(&token)));
        shows(&h, "Not signed in");
        // A sign-in Google has ended (refused at the next use): shown when the sheet opens, and forgotten.
        let after = data.save_google("admin-test", |s| s.google = Some(gs_core::store::GoogleAccount { client_id: "204815550123-q7m3k2vd8rj5bn0e1ha6.apps.googleusercontent.com".into(), client_secret: "s".into(), refresh_token: "dead".into(), ..Default::default() })).unwrap();
        assert!(after.google.is_some());
        h.get_by_label("Done").click();
        h.run_ok();
        assert_eq!(st(&h).dialog, Dialog::None);
        st_mut(&mut h).run(Command::GoogleAccount);
        wait(&mut h, "Google's refusal", |s| matches!(&s.dialog, Dialog::GoogleAccount(GoogleSheet { ended: Some(_), .. })));
        shows(&h, "The Google sign-in has ended. Sign in again.");
        assert!(data.open("admin-test").unwrap().google.is_none());
        assert!(!h.get_by_label("Sign In with Google…").accesskit_node().is_disabled());
        away(&mut h);
        picture(&mut h, &format!("google-account-ended-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// With the saved sign-ins locked, importing a client first asks for the Administrator Password, then goes on.
#[test]
fn importing_a_client_with_the_vault_locked_asks_for_the_password_first() {
    let d = folder("google-locked");
    let data = DataDir { root: d.join("data") };
    let mut secrets = Secrets::default();
    secrets.save_server(saved("Home server", "http://127.0.0.1:9", "a@b.c"));
    data.save("admin-test", &secrets).unwrap();
    let mut h = window(egui::Theme::Light, data.root.clone(), |s| s.rescan = false);
    h.run_ok();
    assert_eq!(st(&h).server_state, ServerState::Locked);
    st_mut(&mut h).dialog = Dialog::None;
    st_mut(&mut h).run(Command::GoogleAccount);
    h.run_ok();
    drop_file(&mut h, &client_file(&d, "installed"));
    assert!(matches!(st(&h).dialog, Dialog::Password { creating: false, .. }), "{:?}", st(&h).dialog);
    st_mut(&mut h).dialog = Dialog::Password { creating: false, password: "admin-test".into(), again: String::new(), error: None, then: None };
    h.run_ok();
    h.get_by_label("Unlock").click();
    h.run_ok();
    assert!(matches!(st(&h).dialog, Dialog::GoogleAccount(_)), "back to the sheet: {:?}", st(&h).dialog);
    shows(&h, "Client ID 204815550123-q7m3…googleusercontent.com");
    let on_disk = data.open("admin-test").unwrap();
    assert!(on_disk.google_client.is_some());
    assert_eq!(on_disk.servers.len(), 1);
}

/// Drops several files and folders on the window at once, as the Finder does.
fn drop_all(h: &mut H<'_>, items: &[PathBuf]) {
    for item in items {
        h.input_mut().dropped_files.push(std::sync::Arc::new(Dropped(item.clone())));
    }
    h.run_ok();
}

#[test]
fn files_and_folders_dropped_on_the_list_become_the_source_and_transfer() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("dropped-{mode}"));
        let trip = d.join("Trip");
        jpeg(&trip.join("Day 2"), "IMG_5001.JPG");
        let loose = d.join("Loose");
        let one = jpeg(&loose, "IMG_5002.JPG");
        let movie = loose.join("IMG_5003.MOV");
        put(&movie, b"not really a movie");
        let notes = loose.join("notes.txt");
        put(&notes, b"not a photo");
        let out = d.join("Copy");
        let o2 = out.clone();
        // Google Takeout was the source: photos dropped on the list are no Takeout, so they become the source.
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from = SourceKind::Takeout;
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(o2.clone());
        });
        h.run_ok();
        let items = vec![trip.clone(), one.clone(), movie.clone(), notes.clone()];
        drop_all(&mut h, &items);
        assert_eq!(st(&h).settings.from, SourceKind::Folder);
        assert_eq!(st(&h).settings.from_items, items);
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "4 items");
        shows(&h, "Photos: 2");
        shows(&h, "Videos: 1");
        shows(&h, "To transfer: 3");
        away(&mut h);
        picture(&mut h, &format!("dropped-items-{mode}"));
        h.get_by_label("Start").click();
        wait(&mut h, "the transfer", |s| matches!(s.phase, Phase::Finished(_)));
        assert_eq!(st(&h).phase, Phase::Finished(None));
        assert!(out.join("Trip/Day 2/IMG_5001.JPG").is_file() && out.join("IMG_5002.JPG").is_file() && out.join("IMG_5003.MOV").is_file());
        // One dropped file alone is the source too, shown by its path.
        drop_all(&mut h, std::slice::from_ref(&one));
        assert_eq!(st(&h).settings.from_items, vec![one.clone()]);
        wait(&mut h, "the scan of one file", |s| s.phase == Phase::Ready);
        shows(&h, &gallery_syncher::ui::tilde(&one));
        shows(&h, "Already there: 1");
        // One folder dropped alone is the folder to read, as before, in place of what was dropped.
        drop_all(&mut h, std::slice::from_ref(&trip));
        assert_eq!(st(&h).settings.from_folder, Some(trip.clone()));
        assert!(st(&h).settings.from_items.is_empty(), "one dropped folder is the folder to read, as before");
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn a_drop_works_whatever_the_list_box_says() {
    let d = folder("dropped-locked");
    let photo = jpeg(&d.join("Loose"), "IMG_5101.JPG");
    // Saved servers, still locked: the box says to unlock them to use Immich.
    let mut secrets = Secrets::default();
    secrets.save_server(saved("Home server", "http://127.0.0.1:9", "a@b.c"));
    let data = DataDir { root: d.join("vaulted") };
    data.save("admin pw", &secrets).unwrap();
    let mut h = window(egui::Theme::Dark, data.root.clone(), |s| s.settings.from = SourceKind::Immich);
    h.run_ok();
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run_ok();
    assert_eq!(st(&h).dialog, Dialog::None);
    shows(&h, "Unlock the saved servers to use Immich.");
    drop_all(&mut h, std::slice::from_ref(&photo));
    assert_eq!(st(&h).settings.from, SourceKind::Folder);
    assert_eq!(st(&h).settings.from_items, vec![photo.clone()]);
    assert_eq!(st(&h).settings.to, DestKind::Immich, "the destination stays");
    h.run_ok();
    shows(&h, "Unlock the saved servers to use Immich.");
}

#[test]
fn resting_on_a_row_shows_a_preview_of_the_photo_or_video() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("preview-{mode}"));
        let src = d.join("Family");
        jpeg(&src, "IMG_5001.JPG");
        put(&src.join("VID_5002.mp4"), &std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/sample.mp4")).unwrap());
        put(&src.join("IMG_5003.JPG"), b"not really a photo");
        let s2 = src.clone();
        let o2 = d.join("Copy");
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from = SourceKind::Folder;
            s.settings.from_folder = Some(s2.clone());
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(o2.clone());
        });
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        // A photo: its picture beside the path.
        hover_row(&mut h, "IMG_5001.JPG, 1.3 KB");
        shows(&h, "Preview of IMG_5001.JPG");
        picture(&mut h, &format!("preview-photo-{mode}"));
        // A video: its frame from the system's own decoder, with a play mark and its length (known here as a
        // server would tell it).
        {
            let job = st(&h).work.as_ref().unwrap().job.clone();
            let mut items = job.items.lock().unwrap();
            items.iter_mut().find(|i| i.asset.filename == "VID_5002.mp4").unwrap().asset.duration_ms = Some(102_000);
        }
        hover_row(&mut h, "VID_5002.mp4, ");
        shows(&h, "Preview of VID_5002.mp4");
        picture(&mut h, &format!("preview-video-{mode}"));
        // A damaged file: the photo mark, and nothing else changes.
        hover_row(&mut h, "IMG_5003.JPG, ");
        shows(&h, "No preview of IMG_5003.JPG");
        picture(&mut h, &format!("preview-none-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

#[test]
fn clear_empties_the_list_and_the_buttons_read_start_pause_clear_cancel() {
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("clear-{mode}"));
        let a = jpeg(&d.join("Pick"), "IMG_6001.JPG");
        let b = jpeg(&d.join("Pick"), "IMG_6002.JPG");
        let o2 = d.join("Copy");
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(o2.clone());
        });
        h.run_ok();
        // Before there is a list, Clear has nothing to do.
        assert!(h.get_by_label("Clear").accesskit_node().is_disabled(), "nothing to clear yet");
        drop_all(&mut h, &[a, b]);
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        shows(&h, "To transfer: 2");
        // Left to right: Start, Pause, Clear, Cancel.
        let x = |h: &H<'_>, l: &str| h.get_by_label(l).rect().center().x;
        assert!(x(&h, "Start") < x(&h, "Pause") && x(&h, "Pause") < x(&h, "Clear") && x(&h, "Clear") < x(&h, "Cancel"), "Start · Pause · Clear · Cancel");
        hover(&mut h, "Clear");
        picture(&mut h, &format!("clear-hover-{mode}"));
        h.get_by_label("Clear").click();
        h.run_ok();
        shows(&h, "Choose a source, or drop files or folders here");
        shows(&h, "All 0");
        assert!(st(&h).work.is_none() && st(&h).settings.from_items.is_empty() && st(&h).settings.from_folder.is_none());
        assert!(st(&h).settings.to_folder.is_some(), "the destination stays");
        away(&mut h);
        picture(&mut h, &format!("cleared-{mode}"));
        results.extend_harness(&mut h);
    }
    results.unwrap();
}

/// The list's Date column shows the date inside each file, and each heading sorts by its column: a first click
/// A to Z (smallest, first state, oldest), a second the other way; ☰ → View → Sort By and its shortcuts do the same,
/// and the order is remembered.
#[test]
fn the_list_shows_each_files_date_and_sorts_by_any_column() {
    use gallery_syncher::ui::{Sort, SortColumn};
    let mut results = egui_kittest::SnapshotResults::default();
    for (theme, mode) in THEMES {
        let d = folder(&format!("sort-{mode}"));
        let src = d.join("Family");
        // The JPEG carries its own date; the others are dated by their files.
        jpeg(&src, "b-photo.JPG");
        put(&src.join("C-movie.mp4"), b"not really a movie");
        put(&src.join("a-photo.png"), b"not really a picture");
        let later = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(src.join("C-movie.mp4")).unwrap().set_modified(later).unwrap();
        let s2 = src.clone();
        let mut h = window(theme, d.join("data"), move |s| {
            s.settings.from_folder = Some(s2.clone());
            s.settings.to = DestKind::Folder;
            s.settings.to_folder = Some(home().join("Sorted"));
        });
        wait(&mut h, "the scan", |s| s.phase == Phase::Ready);
        let order = |h: &H<'_>| -> Vec<String> {
            h.query_all_by_role(egui::accesskit::Role::Label).filter_map(|n| n.accesskit_node().value()).filter(|l| l.contains(", ") && ["a-", "b-", "C-"].iter().any(|p| l.starts_with(p))).map(|l| l.split(',').next().unwrap().to_string()).collect()
        };
        // The scan's own order first: by name as the folder lists it.
        assert_eq!(order(&h), ["C-movie.mp4", "a-photo.png", "b-photo.JPG"]);
        // The JPEG's row reads its EXIF date, not its file's.
        let row = h.get_by_label_contains("b-photo.JPG, ").accesskit_node().value().unwrap();
        assert!(row.ends_with(", Waiting, 3 Aug 2019 10:20"), "{row}");
        let click = |h: &mut H<'_>, c: &str| {
            h.get_by_label(&format!("Sort by {c}")).click();
            h.run_ok();
        };
        click(&mut h, "Name");
        assert_eq!(order(&h), ["a-photo.png", "b-photo.JPG", "C-movie.mp4"], "A to Z, whatever the case");
        click(&mut h, "Name");
        assert_eq!(order(&h), ["C-movie.mp4", "b-photo.JPG", "a-photo.png"], "Z to A");
        click(&mut h, "Size");
        assert_eq!(order(&h)[2], "b-photo.JPG", "the real photo is the largest");
        click(&mut h, "Date");
        assert_eq!(order(&h)[2], "C-movie.mp4", "newest last");
        click(&mut h, "Date");
        assert_eq!(order(&h)[0], "C-movie.mp4", "newest first");
        assert_eq!(st(&h).settings.sort, Some(Sort { column: SortColumn::Date, descending: true }));
        {
            let job = st(&h).work.as_ref().unwrap().job.clone();
            let mut items = job.items.lock().unwrap();
            let n = items.iter().position(|i| i.asset.filename == "a-photo.png").unwrap();
            items[n].status = Status::Failed("The folder is read-only.".into());
            let n = items.iter().position(|i| i.asset.filename == "b-photo.JPG").unwrap();
            items[n].status = Status::Done;
        }
        click(&mut h, "State");
        assert_eq!(order(&h), ["C-movie.mp4", "b-photo.JPG", "a-photo.png"], "waiting, done, failed");
        // The shortcut sorts by name (⌃⌥⌘1, Ctrl+Alt+1 elsewhere).
        let mods = egui::Modifiers { ctrl: true, alt: true, ..egui::Modifiers::COMMAND };
        h.key_press_modifiers(mods, egui::Key::Num1);
        h.run_ok();
        assert_eq!(st(&h).settings.sort, Some(Sort { column: SortColumn::Name, descending: false }));
        assert_eq!(order(&h), ["a-photo.png", "b-photo.JPG", "C-movie.mp4"]);
        click(&mut h, "Date");
        hover(&mut h, "Sort by Date");
        picture(&mut h, &format!("sorted-by-date-{mode}"));
        click(&mut h, "Date");
        away(&mut h);
        picture(&mut h, &format!("sorted-newest-first-{mode}"));
        // ☰ → View: the four ways to sort, Date marked.
        h.get_by_label("Main Menu").click();
        h.run_ok();
        h.get_by_label_contains("View").hover();
        h.run_ok();
        picture(&mut h, &format!("sort-by-menu-{mode}"));
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Sort by Name").click();
        h.run_ok();
        assert_eq!(st(&h).settings.sort, Some(Sort { column: SortColumn::Name, descending: false }), "the menu sorts too");
        h.key_press(egui::Key::Escape);
        h.run_ok();
        // Remembered for the next run.
        let saved = std::fs::read_to_string(d.join("data").join("settings.json")).unwrap();
        assert!(saved.contains("\"Name\""), "{saved}");
        results.extend_harness(&mut h);
    }
    results.unwrap();
}
