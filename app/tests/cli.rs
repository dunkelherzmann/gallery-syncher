//! The command line, run as the real binary with a private data folder. The live test uses the throwaway test
//! server from `scripts/hosts.env` and is skipped without it.

#[path = "../../core/tests/common/repository.rs"]
mod repository;

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn gs(data: &Path, args: &[&str], envs: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_gallery-syncher"));
    c.args(args).env("GALLERY_SYNCHER_DATA", data).env("GALLERY_SYNCHER_PASSWORD", "admin-test").env_remove("IMMICH_PASSWORD");
    for (k, v) in envs {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("not JSON: {}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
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
fn help_and_bad_commands() {
    let d = tempfile::tempdir().unwrap();
    let o = gs(d.path(), &["--help"], &[]);
    assert!(o.status.success());
    let help = String::from_utf8_lossy(&o.stdout);
    for c in ["servers", "login", "logout", "scan", "upload", "download", "transfer", "status"] {
        assert!(help.contains(c), "help names {c}");
    }
    let o = gs(d.path(), &["fly"], &[]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("fly"));
}

#[test]
fn servers_start_empty_and_a_wrong_password_is_refused() {
    let d = tempfile::tempdir().unwrap();
    let o = gs(d.path(), &["servers", "--json"], &[]);
    assert!(o.status.success());
    assert_eq!(json(&o)["servers"], serde_json::json!([]));
    // Save a vault, then try another password.
    let mut s = gs_core::store::Secrets::default();
    s.save_server(gs_core::store::SavedServer { name: "x".into(), url: "https://x".into(), ..Default::default() });
    gs_core::store::DataDir { root: d.path().into() }.save("admin-test", &s).unwrap();
    let o = gs(d.path(), &["servers", "--json"], &[]);
    assert_eq!(json(&o)["servers"][0]["name"], "x");
    assert!(json(&o)["servers"][0].get("token").is_none(), "tokens are never printed");
    let o = gs(d.path(), &["servers"], &[("GALLERY_SYNCHER_PASSWORD", "wrong")]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Wrong Administrator Password"));
}

#[test]
fn a_google_client_file_is_imported_into_the_vault_and_its_secret_never_printed() {
    let d = tempfile::tempdir().unwrap();
    let o = gs(d.path(), &["google-client", "--json"], &[]);
    assert!(o.status.success());
    assert_eq!(json(&o)["client"], Value::Null, "none before an import");
    let f = d.path().join("client.json");
    std::fs::write(&f, r#"{"installed":{"client_id":"123-abc.apps.googleusercontent.com","project_id":"my-photos","client_secret":"GOCSPX-sekrit","redirect_uris":["http://localhost"]}}"#).unwrap();
    let o = gs(d.path(), &["google-client", f.to_str().unwrap()], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("my-photos") && !out.contains("sekrit"), "{out}");
    let o = gs(d.path(), &["google-client", "--json"], &[]);
    assert_eq!(json(&o)["client"]["client_id"], "123-abc.apps.googleusercontent.com");
    assert_eq!(json(&o)["client"]["project_id"], "my-photos");
    assert!(!String::from_utf8_lossy(&o.stdout).contains("sekrit"));
    let saved = gs_core::store::DataDir { root: d.path().into() }.open("admin-test").unwrap();
    assert_eq!(saved.google_client.unwrap().client_secret, "GOCSPX-sekrit", "kept in the vault");
    // A different client forgets the old sign-in (its token only works with the client that made it).
    let dd = gs_core::store::DataDir { root: d.path().into() };
    let mut s = dd.open("admin-test").unwrap();
    s.google = Some(gs_core::store::GoogleAccount { client_id: "123-abc.apps.googleusercontent.com".into(), refresh_token: "r".into(), ..Default::default() });
    dd.save("admin-test", &s).unwrap();
    std::fs::write(&f, r#"{"installed":{"client_id":"456-new.apps.googleusercontent.com","project_id":"other","client_secret":"GOCSPX-two"}}"#).unwrap();
    assert!(gs(d.path(), &["google-client", f.to_str().unwrap()], &[]).status.success());
    let s = dd.open("admin-test").unwrap();
    assert!(s.google.is_none(), "the old client's sign-in is forgotten");
    assert_eq!(s.google_client.unwrap().project_id, "other");
    std::fs::write(&f, r#"{"web":{"client_id":"x","client_secret":"y"}}"#).unwrap();
    let o = gs(d.path(), &["google-client", f.to_str().unwrap()], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Desktop app"));
}

/// A stand-in for Google (token, uploads, albums, media items), answering by path until the test ends.
fn fake_google() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let mut c = c.unwrap();
            let log = log.clone();
            std::thread::spawn(move || {
                let mut got = Vec::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = c.read(&mut buf).unwrap();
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
                let line = req.lines().next().unwrap_or("").to_string();
                let reply = if line.starts_with("POST /token") && req.contains("grant_type=authorization_code") {
                    r#"{"access_token":"at","expires_in":3600,"refresh_token":"rt-1"}"#.to_string()
                } else if line.starts_with("POST /token") {
                    r#"{"access_token":"at","expires_in":3600}"#.to_string()
                } else if line.starts_with("POST /v1/uploads") {
                    "upload-token".to_string()
                } else if line.starts_with("GET /v1/albums") {
                    r#"{"albums":[]}"#.to_string()
                } else if line.starts_with("POST /v1/albums") {
                    r#"{"id":"alb-1"}"#.to_string()
                } else if line.starts_with("POST /v1/mediaItems:batchCreate") {
                    let n = log.lock().unwrap().iter().filter(|r: &&String| r.starts_with("POST /v1/mediaItems")).count();
                    format!(r#"{{"newMediaItemResults":[{{"mediaItem":{{"id":"item-{n}"}}}}]}}"#)
                } else {
                    "{}".to_string()
                };
                log.lock().unwrap().push(req);
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            });
        }
    });
    (url, seen)
}

#[test]
fn google_photos_needs_a_client_and_a_sign_in_then_takes_a_folder_once() {
    let d = tempfile::tempdir().unwrap();
    let pics = d.path().join("pics");
    jpeg(&pics, "a.jpg");
    jpeg(&pics, "b.jpg");
    let to_google = ["transfer", "--from", pics.to_str().unwrap(), "--to", "google", "--json"];
    let o = gs(d.path(), &to_google, &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("google-login"), "{}", String::from_utf8_lossy(&o.stderr));
    let o = gs(d.path(), &["google-login"], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("google-client"));

    let (url, seen) = fake_google();
    let env = [("GALLERY_SYNCHER_GOOGLE_URL", url.as_str()), ("GALLERY_SYNCHER_NO_BROWSER", "1")];
    let f = d.path().join("client.json");
    std::fs::write(&f, r#"{"installed":{"client_id":"cid.apps.googleusercontent.com","project_id":"p","client_secret":"GOCSPX-s"}}"#).unwrap();
    assert!(gs(d.path(), &["google-client", f.to_str().unwrap()], &env).status.success());

    // Sign in: the app prints Google's address; the "browser" comes back to the loopback address with a code.
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_gallery-syncher"));
    c.args(["google-login"]).env("GALLERY_SYNCHER_DATA", d.path()).env("GALLERY_SYNCHER_PASSWORD", "admin-test");
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.stderr(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut err = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    let auth = loop {
        line.clear();
        assert!(std::io::BufRead::read_line(&mut err, &mut line).unwrap() > 0, "no sign-in address printed");
        if let Some(i) = line.find("http") {
            break line[i..].trim().to_string();
        }
    };
    let param = |k: &str| auth.split(['?', '&']).find_map(|kv| kv.strip_prefix(&format!("{k}="))).unwrap().to_string();
    let redirect = param("redirect_uri").replace("%3A", ":").replace("%2F", "/");
    let back = ureq::get(&format!("{redirect}/?state={}&code=the-code", param("state"))).call().unwrap().into_string().unwrap();
    assert!(back.contains("Signed in"));
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let saved = gs_core::store::DataDir { root: d.path().into() }.open("admin-test").unwrap();
    assert_eq!(saved.google.unwrap().refresh_token, "rt-1", "the lasting sign-in is in the vault");

    let o = gs(d.path(), &to_google, &env);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["summary"]["done"], 2);
    let uploads = seen.lock().unwrap().iter().filter(|r| r.starts_with("POST /v1/uploads")).count();
    assert_eq!(uploads, 2);
    // Google shows the app only what it made, so a second run goes by the app's record (CLAUDE.md, Herbert's rule).
    let o = gs(d.path(), &to_google, &env);
    assert_eq!(json(&o)["summary"]["already_there"], 2);
    assert_eq!(seen.lock().unwrap().iter().filter(|r| r.starts_with("POST /v1/uploads")).count(), 2, "nothing sent twice");

    let o = gs(d.path(), &["google-logout", "--json"], &env);
    assert!(o.status.success());
    assert_eq!(json(&o)["revoked"], true);
    assert!(seen.lock().unwrap().iter().any(|r| r.starts_with("POST /revoke") && r.ends_with("token=rt-1")), "the app's access is cancelled at Google");
    assert!(gs_core::store::DataDir { root: d.path().into() }.open("admin-test").unwrap().google.is_none());
}

#[test]
fn folder_to_folder_scans_then_transfers_once() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("src");
    jpeg(&src.join("Trip"), "a.jpg");
    jpeg(&src, "b.jpg");
    std::fs::write(src.join("notes.txt"), "x").unwrap();
    let out = d.path().join("out");
    let (from, to) = (format!("folder:{}", src.display()), format!("folder:{}", out.display()));
    let o = gs(d.path(), &["scan", "--from", &from, "--to", &to, "--json"], &[]);
    let v = json(&o);
    assert_eq!(v["summary"]["photos"], 2);
    assert_eq!(v["summary"]["to_transfer"], 2);
    let o = gs(d.path(), &["transfer", "--from", &from, "--to", &to, "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["summary"]["done"], 2);
    assert!(out.join("Trip/a.jpg").is_file() && out.join("b.jpg").is_file());
    let o = gs(d.path(), &["transfer", "--from", &from, "--to", &to, "--json"], &[]);
    assert_eq!(json(&o)["summary"]["already_there"], 2);
    let o = gs(d.path(), &["status", "--json"], &[]);
    assert_eq!(json(&o)["files_remembered"], 2);
}

#[test]
fn a_takeout_folder_goes_to_a_folder_with_its_dates_and_a_note_for_unmatched_files() {
    let d = tempfile::tempdir().unwrap();
    let t = d.path().join("Takeout/Google Photos/Photos from 2019");
    jpeg(&t, "IMG_1.jpg");
    std::fs::write(t.join("IMG_1.jpg.supplemental-metadata.json"), r#"{"title":"IMG_1.jpg","photoTakenTime":{"timestamp":"1564827630"}}"#).unwrap();
    jpeg(&t, "LONELY.jpg");
    let out = d.path().join("out");
    let o = gs(d.path(), &["import-takeout", d.path().join("Takeout").to_str().unwrap(), "--to", &format!("folder:{}", out.display()), "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    assert_eq!(v["summary"]["done"], 2);
    assert_eq!(v["notes"][0], "1 file has no metadata match; it is listed under Waiting with its file dates.");
    let mtime = std::fs::metadata(out.join("Photos from 2019/IMG_1.jpg")).unwrap().modified().unwrap();
    assert_eq!(mtime.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(), 1564827630, "the capture date from the JSON");
    let o = gs(d.path(), &["transfer", "--from", "immich", "--to", "takeout:/x.zip"], &[]);
    assert_ne!(o.status.code(), Some(0));
}

#[test]
fn apples_export_goes_to_a_folder_with_albums_favourites_and_dates() {
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("iCloud Photos Part 1 of 1");
    jpeg(&part.join("Photos"), "IMG_0001.JPG");
    jpeg(&part.join("Photos"), "IMG_0002.JPG");
    jpeg(&part.join("Photos"), "GONE.JPG");
    std::fs::write(
        part.join("Photos/Photo Details.csv"),
        "imgName,fileChecksum,favorite,hidden,deleted,originalCreationDate,viewCount,importDate\n\
         IMG_0001.JPG,x,yes,no,no,Saturday June 4,2022 12:11 PM GMT,0,Saturday June 4,2022 12:11 PM GMT\n\
         IMG_0002.JPG,y,no,no,no,Monday December 25,2023 7:05 AM GMT,0,Monday December 25,2023 7:05 AM GMT\n\
         GONE.JPG,z,no,no,yes,Monday December 25,2023 7:05 AM GMT,0,Monday December 25,2023 7:05 AM GMT\n",
    )
    .unwrap();
    std::fs::create_dir_all(part.join("Albums")).unwrap();
    std::fs::write(part.join("Albums/Beach.csv"), "Images\nIMG_0001.JPG\n").unwrap();
    let out = d.path().join("out");
    let o = gs(d.path(), &["import-apple-export", part.to_str().unwrap(), "--to", &format!("folder:{}", out.display()), "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["summary"]["done"], 2, "the deleted photo is left out");
    let beach = out.join("Beach/IMG_0001.JPG");
    let secs = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert_eq!(secs(&beach), 1654344660, "the export's date (2022-06-04 12:11 GMT) as the file's time");
    let sidecar = std::fs::read_to_string(out.join("Beach/IMG_0001.JPG.xmp")).expect("a sidecar for the favourite");
    assert!(sidecar.contains("Rating=\"5\"") || sidecar.contains("<xmp:Rating>5"), "{sidecar}");
    let other = walk(&out).into_iter().find(|p| p.ends_with("IMG_0002.JPG")).expect("the photo outside albums");
    assert_eq!(secs(&other), 1703487900);
    assert!(!walk(&out).iter().any(|p| p.ends_with("GONE.JPG")));
}

#[test]
fn immich_commands_need_a_sign_in() {
    let d = tempfile::tempdir().unwrap();
    let o = gs(d.path(), &["upload", d.path().to_str().unwrap()], &[]);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Not signed in"));
}

fn test_server() -> Option<(String, String, String)> {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/hosts.env")).ok()?;
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).map(|v| v.trim().to_string());
    Some((get("IMMICH_TEST_URL")?, get("IMMICH_TEST_EMAIL")?, get("IMMICH_TEST_PASSWORD")?))
}

#[test]
fn live_login_upload_download_and_logout() {
    let Some((url, email, password)) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let pw = [("IMMICH_PASSWORD", "wrong-password")];
    let o = gs(d.path(), &["login", &url, "--email", &email, "--name", "Test"], &pw);
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("Wrong email or password"));
    let pw = [("IMMICH_PASSWORD", password.as_str())];
    let o = gs(d.path(), &["login", &url, "--email", &email, "--name", "Test", "--json"], &pw);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["name"], "Test");
    let vault = std::fs::read(d.path().join("vault.bin")).unwrap();
    assert!(!vault.windows(email.len()).any(|w| w == email.as_bytes()), "vault is sealed");

    let o = gs(d.path(), &["status", "--json"], &[]);
    assert_eq!(json(&o)["server"]["signed_in"], true);

    let src = d.path().join("up");
    jpeg(&src, "cli-one.jpg");
    jpeg(&src.join("Sub"), "cli-two.jpg");
    let o = gs(d.path(), &["scan", src.to_str().unwrap(), "--json"], &[]);
    assert_eq!(json(&o)["summary"]["to_transfer"], 2);
    let o = gs(d.path(), &["upload", src.to_str().unwrap(), "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    assert_eq!(v["summary"]["done"], 2, "{v}");
    let o = gs(d.path(), &["upload", src.to_str().unwrap(), "--json"], &[]);
    assert_eq!(json(&o)["summary"]["already_there"], 2);

    // Download everything into a folder: our two files come back byte for byte.
    let down = d.path().join("down");
    let o = gs(d.path(), &["download", down.to_str().unwrap(), "--json"], &[]);
    assert!(o.status.success(), "{}\n{}", String::from_utf8_lossy(&o.stderr), String::from_utf8_lossy(&o.stdout));
    // Earlier runs left other copies named cli-one; ours is the one with our bytes.
    let ours = std::fs::read(src.join("cli-one.jpg")).unwrap();
    assert!(walk(&down).iter().any(|p| std::fs::read(p).unwrap() == ours), "cli-one came back byte for byte");

    let o = gs(d.path(), &["logout", "--json"], &[]);
    assert!(o.status.success());
    let o = gs(d.path(), &["servers", "--json"], &[]);
    assert_eq!(json(&o)["servers"], serde_json::json!([]));
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[test]
fn live_albums_and_the_mcp_server_answer_from_the_test_server() {
    use std::io::{BufRead, BufReader, Write};
    let Some((url, email, password)) = test_server() else {
        eprintln!("no scripts/hosts.env: live test skipped");
        return;
    };
    let d = tempfile::tempdir().unwrap();
    let o = gs(d.path(), &["login", &url, "--email", &email, "--name", "Test"], &[("IMMICH_PASSWORD", password.as_str())]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let o = gs(d.path(), &["albums", "--json"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(json(&o)["albums"].is_array());

    // The MCP server, as an AI app drives it: one JSON-RPC message per line.
    let mut child = Command::new(env!("CARGO_BIN_EXE_gallery-syncher"))
        .arg("mcp")
        .env("GALLERY_SYNCHER_DATA", d.path())
        .env("GALLERY_SYNCHER_PASSWORD", "admin-test")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |msg: Value| -> Value {
        writeln!(input, "{msg}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    };
    let init = ask(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } } }));
    assert_eq!(init["result"]["serverInfo"]["name"], "gallery-syncher");
    assert_eq!(init["result"]["serverInfo"]["version"], repository::version());
    let call = ask(serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "suggest_albums", "arguments": {} } }));
    assert_ne!(call["result"]["isError"], true, "{call}");
    assert!(call["result"]["structuredContent"]["result"].is_array());
    let unknown = ask(serde_json::json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "create_albums", "arguments": { "names": ["No such album"] } } }));
    assert_eq!(unknown["result"]["isError"], true);
    drop(input);
    assert!(child.wait().unwrap().success());
}

/// Windows: bare paths with a drive letter are folders, and `photos` is the iCloud for Windows folder (here in a
/// test user folder: USERPROFILE points at the test's own folder).
#[cfg(windows)]
#[test]
fn windows_paths_and_the_icloud_for_windows_folder() {
    let d = tempfile::tempdir().unwrap();
    let help = String::from_utf8_lossy(&gs(d.path(), &["help"], &[]).stdout).to_string();
    assert!(help.contains("iCloud for Windows") && !help.contains("Mac's"), "{help}");
    let src = d.path().join("src");
    jpeg(&src, "a.jpg");
    let profile = d.path().join("profile");
    let user = [("USERPROFILE", profile.to_str().unwrap())];
    let src_text = src.display().to_string();
    assert!(src_text.contains(":\\"), "a Windows path: {src_text}");
    // Not set up yet.
    let o = gs(d.path(), &["transfer", "--from", &src_text, "--to", "photos"], &user);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("iCloud for Windows isn't set up"), "{}", String::from_utf8_lossy(&o.stderr));
    let icloud = profile.join("Pictures").join("iCloud Photos").join("Photos");
    std::fs::create_dir_all(&icloud).unwrap();
    let o = gs(d.path(), &["transfer", "--from", &src_text, "--to", "photos", "--json"], &user);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["summary"]["done"], 1);
    assert!(icloud.join("a.jpg").is_file());
    let o = gs(d.path(), &["transfer", "--from", &src_text, "--to", "photos", "--json"], &user);
    assert_eq!(json(&o)["summary"]["already_there"], 1, "remembered and still there");
    // And back out of it, by its bare path.
    let out = d.path().join("out");
    let o = gs(d.path(), &["transfer", "--from", "photos", "--to", &out.display().to_string(), "--json"], &user);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(out.join("a.jpg").is_file());
}
