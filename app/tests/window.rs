//! Drives the window without opening one: draws it off screen, clicks through it by its accessibility labels, and
//! saves pictures to `target/pictures/` for a look. Every test keeps its data in a private temporary folder, never
//! in the app's real one. The live test uses the throwaway test server from `scripts/hosts.env`.

use egui_kittest::{kittest::Queryable, Harness};
use gallery_syncher::ui::{AppState, Command, DestKind, Dialog, Phase, ServerState, SourceKind};
use gs_core::store::DataDir;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type H<'a> = Harness<'a, Option<AppState>>;

fn window<'a>(theme: egui::Theme, data: PathBuf, prepare: impl Fn(&mut AppState) + 'a) -> H<'a> {
    Harness::builder().with_size([1000.0, 640.0]).with_pixels_per_point(2.0).with_step_dt(1.0 / 60.0).with_max_steps(12).with_theme(theme).with_os(egui::os::OperatingSystem::Mac).wgpu().build_ui_state(
        move |ui, state: &mut Option<AppState>| {
            state
                .get_or_insert_with(|| {
                    let mut s = AppState::new(ui.ctx(), DataDir { root: data.clone() });
                    s.load();
                    prepare(&mut s);
                    s
                })
                .draw(ui);
        },
        None,
    )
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

fn picture(h: &mut H<'_>, name: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/pictures");
    std::fs::create_dir_all(&dir).unwrap();
    h.render().expect("drawing off screen").save(dir.join(name)).unwrap();
}

fn shows(h: &H<'_>, text: &str) {
    assert!(h.query_all_by_label(text).count() > 0, "\"{text}\" is not shown");
}

/// Focuses a field, then types into it.
fn type_into(h: &mut H<'_>, role: egui::Role, label: &str, text: &str) {
    h.get_by_role_and_label(role, label).focus();
    h.run_ok();
    h.get_by_role_and_label(role, label).type_text(text);
    h.run_ok();
}

fn jpeg(dir: &Path, name: &str) -> PathBuf {
    let mut bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/sample.jpg")).unwrap();
    let mut extra = [0u8; 16];
    getrandom::fill(&mut extra).unwrap();
    bytes.extend_from_slice(&extra);
    std::fs::create_dir_all(dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn the_first_run_invites_to_choose_a_source_in_both_appearances() {
    for (theme, file) in [(egui::Theme::Light, "first-run-light.png"), (egui::Theme::Dark, "first-run-dark.png")] {
        let d = tempfile::tempdir().unwrap();
        let mut h = window(theme, d.path().into(), |_| {});
        h.run_ok();
        shows(&h, "Server: Not signed in");
        shows(&h, "Choose a source, or drop a folder here");
        shows(&h, "Nothing to transfer yet");
        shows(&h, "Photos: —");
        shows(&h, "All 0");
        picture(&mut h, file);
        h.get_by_label("Main Menu").click();
        h.run_ok();
        h.get_by_label_contains("Transfer").hover();
        h.run_ok();
        picture(&mut h, &file.replace("first-run", "main-menu"));
    }
}

#[test]
fn a_folder_goes_to_another_folder_through_the_window() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("Family");
    jpeg(&src.join("2019"), "IMG_3998.JPG");
    jpeg(&src, "IMG_4019.JPG");
    std::fs::write(src.join("IMG_4021.MOV"), b"not really a movie").unwrap();
    let out = d.path().join("Copy");
    let (s2, o2) = (src.clone(), out.clone());
    let mut h = window(egui::Theme::Light, d.path().join("data"), move |s| {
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
    // Leave one out.
    h.get_by_label("Deselect All").click();
    h.run_ok();
    shows(&h, "To transfer: 0");
    h.get_by_label("Select All").click();
    h.run_ok();
    picture(&mut h, "ready-light.png");
    h.get_by_label("Start").click();
    wait(&mut h, "the transfer", |s| matches!(s.phase, Phase::Finished(_)));
    assert_eq!(st(&h).phase, Phase::Finished(None));
    shows(&h, "Finished · 3 of 3 done");
    shows(&h, "Done 3");
    assert!(out.join("2019/IMG_3998.JPG").is_file() && out.join("IMG_4019.JPG").is_file() && out.join("IMG_4021.MOV").is_file());
    picture(&mut h, "finished-light.png");
    // The filter and Find narrow the list.
    h.get_by_label("Find").focus();
    h.run_ok();
    st_mut(&mut h).find = "4019".into();
    h.run_ok();
    assert_eq!(h.query_all_by_label_contains("Transfer IMG_").count() + h.query_all_by_label_contains("Transfer 2019").count(), 1, "one row's tick box");
    // A second scan finds everything already there.
    st_mut(&mut h).find.clear();
    st_mut(&mut h).rescan = true;
    wait(&mut h, "the second scan", |s| s.phase == Phase::Ready);
    shows(&h, "Already there: 3");
    shows(&h, "Nothing to transfer: the destination has everything");
}

#[test]
fn keep_on_top_and_appearance_are_remembered() {
    let d = tempfile::tempdir().unwrap();
    let mut h = window(egui::Theme::Light, d.path().into(), |_| {});
    h.run_ok();
    h.get_by_label("Keep on Top").click();
    h.run_ok();
    assert!(st(&h).settings.keep_on_top);
    st_mut(&mut h).run(Command::Appear(gallery_syncher::ui::Appearance::Dark));
    let saved = std::fs::read_to_string(d.path().join("settings.json")).unwrap();
    assert!(saved.contains("\"keep_on_top\": true") && saved.contains("Dark"), "{saved}");
}

#[test]
fn the_sign_in_sheet_and_the_unlock_prompt() {
    let d = tempfile::tempdir().unwrap();
    let mut h = window(egui::Theme::Light, d.path().into(), |_| {});
    h.run_ok();
    h.get_by_label("Server: Not signed in").click();
    h.run_ok();
    picture(&mut h, "server-menu-light.png");
    h.get_by_label_contains("Sign In…").click();
    h.run_ok();
    assert!(matches!(st(&h).dialog, Dialog::SignIn(_)));
    shows(&h, "Sign In to Immich");
    h.get_by_role_and_label(egui::Role::TextInput, "Server URL").type_text("https://photos.family.lan");
    h.run_ok();
    picture(&mut h, "sign-in-light.png");
    // The sheet's Cancel is drawn after the footer's.
    h.get_all_by_label("Cancel").last().unwrap().click();
    h.run_ok();
    assert_eq!(st(&h).dialog, Dialog::None);

    // With saved servers, the app asks for the Administrator Password at the start.
    let mut secrets = gs_core::store::Secrets::default();
    secrets.save_server(gs_core::store::SavedServer { name: "Home server".into(), url: "http://127.0.0.1:9".into(), email: "a@b.c".into(), token: "t".into(), trust_self_signed: false });
    let data = DataDir { root: d.path().join("vaulted") };
    data.save("admin pw", &secrets).unwrap();
    let mut h = window(egui::Theme::Dark, data.root.clone(), |_| {});
    h.run_ok();
    shows(&h, "Unlock Saved Servers");
    assert_eq!(st(&h).server_state, ServerState::Locked);
    picture(&mut h, "unlock-dark.png");
    st_mut(&mut h).dialog = Dialog::Password { creating: false, password: "nope".into(), again: String::new(), error: None, then: None };
    h.get_by_label("Unlock").click();
    h.run_ok();
    shows(&h, "Wrong Administrator Password, or the vault is damaged.");
    st_mut(&mut h).dialog = Dialog::Password { creating: false, password: "admin pw".into(), again: String::new(), error: None, then: None };
    h.run_ok();
    h.get_by_label("Unlock").click();
    // Nothing answers at that address: the picker says so, and the vault stays open.
    wait(&mut h, "the connection", |s| matches!(s.server_state, ServerState::Lost(..)));
    assert!(st(&h).vault.is_some());
    shows(&h, "Server: Home server Not signed in");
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
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("Family");
    for n in 0..4 {
        jpeg(&src.join("2019"), &format!("IMG_40{n:02}.JPG"));
    }
    let s2 = src.clone();
    let mut h = window(egui::Theme::Dark, d.path().join("data"), move |s| {
        s.settings.from = SourceKind::Folder;
        s.settings.from_folder = Some(s2.clone());
    });
    h.run_ok();
    shows(&h, "Sign in to an Immich server to use it.");
    st_mut(&mut h).run(Command::SignIn);
    h.run_ok();
    h.get_by_role_and_label(egui::Role::TextInput, "Server URL").focus();
    h.run_ok();
    h.get_by_role_and_label(egui::Role::TextInput, "Server URL").type_text(&url);
    h.run_ok();
    h.get_by_role_and_label(egui::Role::TextInput, "Email").focus();
    h.run_ok();
    wait(&mut h, "the server check", |s| matches!(&s.dialog, Dialog::SignIn(f) if !matches!(f.check, gallery_syncher::ui::Check::Checking | gallery_syncher::ui::Check::NotYet)));
    type_into(&mut h, egui::Role::TextInput, "Email", &email);
    type_into(&mut h, egui::Role::PasswordInput, "Password", "wrong-password");
    // The Name was filled from the server's address; give it our own.
    if let Dialog::SignIn(f) = &mut st_mut(&mut h).dialog {
        assert_eq!(f.name, gallery_syncher::ui::host(&url));
        f.name = "Test server".into();
    }
    h.run_ok();
    h.run_ok();
    h.get_by_label("Sign In").click();
    wait(&mut h, "the refused login", |s| matches!(&s.dialog, Dialog::SignIn(f) if f.error.is_some()));
    shows(&h, "Wrong email or password. Nothing was saved.");
    picture(&mut h, "sign-in-refused-dark.png");
    if let Dialog::SignIn(f) = &mut st_mut(&mut h).dialog {
        f.password = password.clone();
    }
    h.get_by_label("Sign In").click();
    wait(&mut h, "the password sheet", |s| matches!(s.dialog, Dialog::Password { creating: true, .. }));
    st_mut(&mut h).dialog = Dialog::Password { creating: true, password: "admin pw".into(), again: "admin pw".into(), error: None, then: match &st(&h).dialog {
        Dialog::Password { then, .. } => then.clone(),
        _ => None,
    } };
    h.run_ok();
    h.get_by_label("Save").click();
    wait(&mut h, "the scan against the server", |s| s.phase == Phase::Ready);
    shows(&h, "Server: Test server Signed in");
    shows(&h, "To transfer: 4");
    h.get_by_label("Start").click();
    wait(&mut h, "the upload", |s| matches!(s.phase, Phase::Finished(_)));
    assert_eq!(st(&h).phase, Phase::Finished(None));
    shows(&h, "Done 4");
    picture(&mut h, "uploaded-dark.png");
    // The vault holds the sign-in, sealed.
    let vault = DataDir { root: d.path().join("data") };
    assert_eq!(vault.open("admin pw").unwrap().current().unwrap().name, "Test server");
}
