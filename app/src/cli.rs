//! The command line: the same core as the window (SPECIFICATION section 5). Every command takes `--json`.
//!
//! Passwords are never taken as arguments: the Administrator Password comes from `GALLERY_SYNCHER_PASSWORD` or is
//! asked for, and so is the Immich password (`IMMICH_PASSWORD`).

use crate::ui::host;
use gs_core::immich::Server;
use gs_core::route::{self, Place, Summary};
use gs_core::state::State;
use gs_core::store::{DataDir, SavedServer, Secrets};
use gs_core::transfer::{self, Job, Status};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HELP: &str = "Gallery Syncher moves photos and videos, with their metadata, between a folder, Immich and the Mac's
Photos library (iCloud Photos), and from a Google Takeout.

Usage: gallery-syncher <command> [options]

Commands:
  servers                      List the saved Immich servers (the current one is marked).
  login <url> --email <email>  Sign in to an Immich server and save it. Options: --name <name>, --trust
                               (accept the server's self-signed certificate).
  logout [<name>]              Sign out of a saved server (the current one by default) and forget it.
  use <name>                   Make a saved server the current one.
  scan <folder>                Count what a folder holds and what the current server already has.
  upload <folder>              Upload a folder (subfolders included) to the current server.
  import-takeout <archive>...  Upload a Google Takeout (its .zip or .tgz parts, or the unpacked folder) to the
                               current server, with each photo's date, place, favourite and albums.
  import-apple-export <zip>... Upload Apple's export of iCloud Photos (privacy.apple.com; its .zip parts or the
                               unpacked folder) to the current server, with favourites, hidden photos and albums.
  download <folder>            Download from the current server into a folder, a subfolder per album.
                               Option: --album <name> (repeat it; everything when left out).
  photos-to-immich             Upload the Mac's Photos library (iCloud Photos) to the current server, with
                               albums, favourites and Live Photos.
  immich-to-photos             Import from the current server into the Photos library (--album as for download).
  transfer --from <place> --to <place>
                               Any source to any destination. Places: folder:<path>, immich,
                               immich:<album>,<album>, google (Google Photos, a destination only;
                               google:<album> puts everything in one album), drive (Google Drive, a
                               destination only: the folder Syncher at the top of Drive, a folder per album),
                               photos (photos:edited-originals also sends the
                               original of each edited photo), takeout:<archive>,<archive> and
                               apple-export:<zip>,<zip> (Apple's export of iCloud Photos; sources only).
                               scan takes --from and --to the same way.
  status                       The current server, whether you're signed in, and what the app remembers.
  albums                       The automatic albums the current server's photos suggest (trips and events).
                               albums create [--name <name>]... makes them (all when no name is given), marked
                               “Made by Gallery Syncher”; albums skip --name <name> stops suggesting one.
  google-client [<file.json>]  Import your own Google Cloud OAuth client (type “Desktop app”; how to make one:
                               docs/google-cloud-setup.md) into the saved sign-ins, or show the one imported.
                               Its secret is never printed.
  google-login                 Sign in to Google in the browser (needs google-client first), for Google Photos and Drive.
  google-logout                Sign out of Google and cancel the app's access there (the imported client stays).
  immich-to-google             Send the current server's photos and videos to Google Photos, into albums named as
                               on Immich (--album as for download). photos-to-google does the same from the
                               Photos library. Any source goes with transfer --to google.
  mcp                          Serve the same to an AI app (Claude Code and others) over MCP on stdin/stdout;
                               mcp --http <port> serves it at http://127.0.0.1:<port>/mcp with a token
                               (GALLERY_SYNCHER_MCP_TOKEN, or a new one printed at the start).

Every command takes --json for output a program can read. Moving commands take --limit <n> to move only
the first n files.

The Administrator Password that locks the saved sign-ins comes from GALLERY_SYNCHER_PASSWORD, or is asked for.
The Immich password for login comes from IMMICH_PASSWORD, or is asked for; it is never saved.
";

/// The help, with iCloud Photos as this system reaches it: on Windows, the iCloud for Windows folder.
fn help() -> String {
    if !cfg!(windows) {
        return HELP.to_string();
    }
    let swaps = [
        ("Immich and the Mac's\nPhotos library (iCloud Photos), and from a Google Takeout.", "Immich and iCloud Photos\n(the iCloud for Windows folder), and from a Google Takeout or Apple's export."),
        ("Upload the Mac's Photos library (iCloud Photos) to the current server, with\n                               albums, favourites and Live Photos.", "Upload the iCloud for Windows Photos folder (iCloud Photos) to the current\n                               server."),
        ("Import from the current server into the Photos library (--album as for download).", "Copy from the current server into the iCloud for Windows Photos folder,\n                               which uploads it to iCloud Photos (--album as for download)."),
        ("photos (photos:edited-originals also sends the\n                               original of each edited photo)", "photos (the iCloud for Windows\n                               folder)"),
    ];
    swaps.iter().fold(HELP.to_string(), |h, (mac, win)| {
        debug_assert!(h.contains(mac), "help text moved: {mac}");
        h.replace(mac, win)
    })
}

struct Args {
    command: String,
    positional: Vec<String>,
    json: bool,
    email: Option<String>,
    name: Option<String>,
    trust: bool,
    albums: Vec<String>,
    from: Option<String>,
    to: Option<String>,
    /// Only the first N files (to try a route on a few).
    limit: Option<usize>,
    /// Album names (`albums create`, `albums skip`).
    names: Vec<String>,
    /// `mcp --http <port>`: serve on 127.0.0.1 instead of stdin and stdout.
    http: Option<u16>,
}

fn parse(args: Vec<String>) -> Result<Args, String> {
    let mut a = Args { command: String::new(), positional: vec![], json: false, email: None, name: None, trust: false, albums: vec![], from: None, to: None, limit: None, names: vec![], http: None };
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut value = |flag: &str| it.next().ok_or_else(|| format!("{flag} needs a value."));
        match arg.as_str() {
            "--json" => a.json = true,
            "--trust" => a.trust = true,
            "--email" => a.email = Some(value("--email")?),
            // A server's name for login; an album's (repeatable) for albums.
            "--name" => {
                let v = value("--name")?;
                if a.command == "albums" { a.names.push(v) } else { a.name = Some(v) }
            }
            "--album" => a.albums.push(value("--album")?),
            "--from" => a.from = Some(value("--from")?),
            "--to" => a.to = Some(value("--to")?),
            "--http" => a.http = Some(value("--http")?.parse().map_err(|_| "--http needs a port number.".to_string())?),
            "--limit" => a.limit = Some(value("--limit")?.parse().map_err(|_| "--limit needs a number.".to_string())?),
            "-h" | "--help" => a.command = "help".into(),
            s if s.starts_with("--") => return Err(format!("Unknown option {s}.")),
            _ if a.command.is_empty() => a.command = arg,
            _ => a.positional.push(arg),
        }
    }
    if a.command.is_empty() {
        a.command = "help".into();
    }
    Ok(a)
}

/// A failure: the message and the exit code (1 for errors, 2 for wrong usage).
pub(crate) struct Fail(pub(crate) String, pub(crate) i32);

impl From<String> for Fail {
    fn from(s: String) -> Fail {
        Fail(s, 1)
    }
}

fn usage(s: impl Into<String>) -> Fail {
    Fail(s.into(), 2)
}

pub fn run(args: Vec<String>) -> i32 {
    let args = match parse(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\nRun gallery-syncher --help for the commands.");
            return 2;
        }
    };
    let json_out = args.json;
    match dispatch(args) {
        Ok((value, text, code)) => {
            if json_out {
                println!("{}", serde_json::to_string_pretty(&value).unwrap());
            } else if !text.is_empty() {
                println!("{text}");
            }
            code
        }
        Err(Fail(msg, code)) => {
            if json_out {
                println!("{}", json!({ "error": msg }));
            }
            eprintln!("{msg}");
            if code == 2 {
                eprintln!("Run gallery-syncher --help for the commands.");
            }
            code
        }
    }
}

type Out = Result<(Value, String, i32), Fail>;

fn dispatch(a: Args) -> Out {
    let data = DataDir::default_location();
    match a.command.as_str() {
        "help" => {
            let help = help();
            Ok((json!({ "help": help }), help.trim_end().into(), 0))
        }
        "servers" => servers(&data, &a),
        "login" => login(&data, &a),
        "logout" => logout(&data, &a),
        "use" => use_server(&data, &a),
        "status" => status(&data, &a),
        "albums" => auto_albums(&data, &a),
        "google-client" => google_client(&data, &a),
        "google-login" => google_login(&data, &a),
        "google-logout" => google_logout(&data, &a),
        "mcp" if a.http.is_some() => {
            // The token comes from GALLERY_SYNCHER_MCP_TOKEN, or a new one is made and printed once.
            let token = std::env::var("GALLERY_SYNCHER_MCP_TOKEN").unwrap_or_else(|_| {
                let t = crate::mcp::new_token();
                eprintln!("Token: {t}");
                t
            });
            crate::mcp::serve_http(&data, a.http.unwrap_or(0), &token).map(|_| (json!(null), String::new(), 0)).map_err(|e| Fail(e, 1))
        }
        "mcp" => crate::mcp::serve(&data).map(|_| (json!(null), String::new(), 0)).map_err(|e| Fail(e, 1)),
        "scan" | "transfer" | "upload" | "download" | "import-takeout" | "import-apple-export" | "photos-to-immich" | "immich-to-photos" | "immich-to-google" | "photos-to-google" => {
            let (from, to) = route_of(&a)?;
            move_files(&data, &a, from, to, a.command == "scan")
        }
        other => Err(usage(format!("\"{other}\" isn't a command."))),
    }
}

fn one_folder(a: &Args, what: &str) -> Result<String, Fail> {
    match a.positional.as_slice() {
        [f] => Ok(format!("folder:{f}")),
        _ => Err(usage(format!("{} needs one folder: gallery-syncher {} <folder>.", a.command, what))),
    }
}

/// The source and destination a moving command names.
fn route_of(a: &Args) -> Result<(Place, Place), Fail> {
    let (from, to) = match a.command.as_str() {
        "upload" => (one_folder(a, "upload")?, "immich".to_string()),
        "import-takeout" if !a.positional.is_empty() => (format!("takeout:{}", a.positional.join(",")), a.to.clone().unwrap_or_else(|| "immich".into())),
        "import-takeout" => return Err(usage("import-takeout needs the Takeout archives or folder: gallery-syncher import-takeout <archive>...")),
        "import-apple-export" if !a.positional.is_empty() => (format!("apple-export:{}", a.positional.join(",")), a.to.clone().unwrap_or_else(|| "immich".into())),
        "import-apple-export" => return Err(usage("import-apple-export needs the export's .zip parts or folder: gallery-syncher import-apple-export <zip>...")),
        "download" => (format!("immich:{}", a.albums.join(",")), one_folder(a, "download")?),
        "photos-to-immich" => ("photos".to_string(), "immich".to_string()),
        "immich-to-photos" => (format!("immich:{}", a.albums.join(",")), "photos".to_string()),
        "immich-to-google" => (format!("immich:{}", a.albums.join(",")), "google".to_string()),
        "photos-to-google" => ("photos".to_string(), "google".to_string()),
        "scan" if a.from.is_none() => (one_folder(a, "scan")?, a.to.clone().unwrap_or_else(|| "immich".into())),
        _ => (
            a.from.clone().ok_or_else(|| usage(format!("{} needs --from <place>.", a.command)))?,
            a.to.clone().ok_or_else(|| usage(format!("{} needs --to <place>.", a.command)))?,
        ),
    };
    let (from, to) = (Place::parse(&from).map_err(usage)?, Place::parse(&to).map_err(usage)?);
    if from.same_kind(&to) && !matches!(from, Place::Folder(_)) {
        return Err(usage("The source and the destination are the same place."));
    }
    Ok((from, to))
}

fn admin_password(data: &DataDir) -> Result<String, Fail> {
    if let Ok(p) = std::env::var("GALLERY_SYNCHER_PASSWORD") {
        if !data.has_vault() && p.chars().count() < gs_core::store::MIN_PASSWORD {
            return Err(Fail("Use at least 8 characters for the Administrator Password. Nothing was saved.".into(), 1));
        }
        return Ok(p);
    }
    if data.has_vault() {
        return rpassword::prompt_password("Administrator Password: ").map_err(|e| Fail(e.to_string(), 1));
    }
    let p = rpassword::prompt_password("Choose an Administrator Password for the saved sign-ins: ").map_err(|e| Fail(e.to_string(), 1))?;
    let again = rpassword::prompt_password("Type it again: ").map_err(|e| Fail(e.to_string(), 1))?;
    if p.chars().count() < gs_core::store::MIN_PASSWORD {
        return Err(Fail("Use at least 8 characters for the Administrator Password. Nothing was saved.".into(), 1));
    }
    if p != again {
        return Err(Fail("The two passwords differ. Nothing was saved.".into(), 1));
    }
    Ok(p)
}

fn unlock(data: &DataDir) -> Result<(String, Secrets), Fail> {
    let pw = admin_password(data)?;
    let secrets = data.open(&pw)?;
    Ok((pw, secrets))
}

/// The current server, connected with its saved token.
fn connect(s: &SavedServer) -> Result<Server, String> {
    Ok(Server::connect_pinned(&s.url, s.trust_self_signed, s.cert_pin.as_deref())?.with_token(&s.token))
}

fn server_json(s: &SavedServer, current: bool) -> Value {
    json!({ "name": s.name, "url": s.url, "email": s.email, "current": current, "trust_self_signed": s.trust_self_signed })
}

fn servers(data: &DataDir, _a: &Args) -> Out {
    if !data.has_vault() {
        return Ok((json!({ "servers": [] }), "No saved servers. Sign in with gallery-syncher login <url> --email <email>.".into(), 0));
    }
    let (_, secrets) = unlock(data)?;
    let cur = secrets.current.clone();
    let list: Vec<Value> = secrets.servers.iter().map(|s| server_json(s, cur.as_deref() == Some(&s.name))).collect();
    let text = if secrets.servers.is_empty() {
        "No saved servers.".to_string()
    } else {
        secrets
            .servers
            .iter()
            .map(|s| format!("{} {}  {}  {}", if cur.as_deref() == Some(&s.name) { "*" } else { " " }, s.name, s.url, s.email))
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok((json!({ "servers": list }), text, 0))
}

/// `google-client <file>` imports the user's OAuth client into the vault; with no file, shows the one imported.
fn google_client(data: &DataDir, a: &Args) -> Out {
    let shown = |c: &gs_core::store::GoogleClient| json!({ "client_id": c.client_id, "project_id": c.project_id });
    match a.positional.as_slice() {
        [] => {
            if !data.has_vault() {
                return Ok((json!({ "client": null }), "No Google client imported. See docs/google-cloud-setup.md, then run gallery-syncher google-client <file.json>.".into(), 0));
            }
            let (_, secrets) = unlock(data)?;
            Ok(match &secrets.google_client {
                Some(c) => (json!({ "client": shown(c) }), format!("Google client for project {}: {}", c.project_id, c.client_id), 0),
                None => (json!({ "client": null }), "No Google client imported. See docs/google-cloud-setup.md, then run gallery-syncher google-client <file.json>.".into(), 0),
            })
        }
        [file] => {
            let text = std::fs::read_to_string(file).map_err(|e| Fail(format!("Can't read {file} ({e}).", ), 1))?;
            let client = gs_core::google::read_client(&text).map_err(|e| Fail(format!("{e} Nothing was saved."), 1))?;
            let (pw, mut secrets) = unlock(data)?;
            // A different client can't refresh the old account's token: sign in again with the new one.
            secrets.set_google_client(client.clone());
            data.save(&pw, &secrets)?;
            let text = format!("Imported the Google client for project {} ({}). You can delete {file} now: the saved sign-ins keep it.", client.project_id, client.client_id);
            Ok((json!({ "client": shown(&client) }), text, 0))
        }
        _ => Err(usage("google-client takes one file: gallery-syncher google-client <file.json>.")),
    }
}

/// `google-login`: signs in to Google in the browser with the imported client, and keeps the lasting sign-in in
/// the vault. `GALLERY_SYNCHER_NO_BROWSER` only prints the address (for tests and machines with no browser).
fn google_login(data: &DataDir, _a: &Args) -> Out {
    const NO_CLIENT: &str = "Import your Google client first: gallery-syncher google-client <file.json> (docs/google-cloud-setup.md).";
    if !data.has_vault() {
        return Err(Fail(NO_CLIENT.into(), 1));
    }
    let (pw, mut secrets) = unlock(data)?;
    let client = secrets.google_client.clone().ok_or_else(|| Fail(NO_CLIENT.into(), 1))?;
    let endpoints = gs_core::google::Endpoints::from_env();
    let sign_in = gs_core::google::SignIn::start(&client.client_id, &endpoints)?;
    eprintln!("Sign in to Google in your browser. If it didn't open, go to:\n{}", sign_in.url);
    crate::open_in_browser(&sign_in.url);
    let account = sign_in.finish(&client.client_id, &client.client_secret, &endpoints, Duration::from_secs(600))?;
    secrets.google = Some(account);
    data.save(&pw, &secrets)?;
    Ok((json!({ "signed_in": true, "project_id": client.project_id }), "Signed in to Google. Google Photos is ready as a destination (--to google).".into(), 0))
}

fn google_logout(data: &DataDir, _a: &Args) -> Out {
    if !data.has_vault() {
        return Ok((json!({ "signed_in": false }), "Not signed in to Google.".into(), 0));
    }
    let (pw, mut secrets) = unlock(data)?;
    let Some(account) = secrets.google.take() else { return Ok((json!({ "signed_in": false }), "Not signed in to Google.".into(), 0)) };
    // Cancel the app's access at Google when it answers; forget the sign-in either way.
    let revoked = gs_core::google::revoke(&account.refresh_token, &gs_core::google::Endpoints::from_env()).is_ok();
    data.save(&pw, &secrets)?;
    let text = if revoked { "Signed out of Google and cancelled the app's access there. The imported client stays." } else { "Signed out of Google. Google didn't answer, so the app's access there ends when the sign-in does. The imported client stays." };
    Ok((json!({ "signed_in": false, "revoked": revoked }), text.into(), 0))
}

fn login(data: &DataDir, a: &Args) -> Out {
    let [url] = a.positional.as_slice() else { return Err(usage("login needs the server's address: gallery-syncher login <url> --email <email>.")) };
    let email = a.email.clone().ok_or_else(|| usage("login needs --email <email>."))?;
    let (pw, mut secrets) = unlock(data)?;
    let mut server = Server::connect(url, a.trust)?;
    let password = match std::env::var("IMMICH_PASSWORD") {
        Ok(p) => p,
        Err(_) => rpassword::prompt_password(format!("Immich password for {email}: ")).map_err(|e| Fail(e.to_string(), 1))?,
    };
    let token = server.login(&email, &password).map_err(|e| if e.starts_with("Wrong") { format!("{e} Nothing was saved.") } else { e })?;
    let name = a.name.clone().unwrap_or_else(|| host(url));
    let saved = SavedServer { name: name.clone(), url: gs_core::immich::normalise_url(url), email: email.clone(), token, trust_self_signed: a.trust, cert_pin: server.cert_pin() };
    secrets.save_server(saved.clone());
    data.save(&pw, &secrets)?;
    let text = format!("Signed in to {name} (Immich {}) as {email}. It is now the current server.", server.version);
    let mut v = server_json(&saved, true);
    v["version"] = json!(server.version.to_string());
    Ok((v, text, 0))
}

fn logout(data: &DataDir, a: &Args) -> Out {
    let (pw, mut secrets) = unlock(data)?;
    let name = match a.positional.as_slice() {
        [n] => n.clone(),
        [] => secrets.current.clone().ok_or_else(|| Fail("No server is signed in.".into(), 1))?,
        _ => return Err(usage("logout takes one server name.")),
    };
    let saved = secrets.servers.iter().find(|s| s.name == name).cloned().ok_or_else(|| Fail(format!("There is no saved server named \"{name}\"."), 1))?;
    // End the token on the server when it answers; forget it either way.
    let ended = connect(&saved).and_then(|mut s| s.logout()).is_ok();
    secrets.remove_server(&name);
    data.save(&pw, &secrets)?;
    let text = if ended { format!("Signed out of {name}.") } else { format!("Forgot {name}; the server didn't answer, so its sign-in ends when it expires.") };
    Ok((json!({ "signed_out": name, "server_answered": ended }), text, 0))
}

fn use_server(data: &DataDir, a: &Args) -> Out {
    let [name] = a.positional.as_slice() else { return Err(usage("use needs a server name.")) };
    let (pw, mut secrets) = unlock(data)?;
    if !secrets.servers.iter().any(|s| &s.name == name) {
        return Err(Fail(format!("There is no saved server named \"{name}\"."), 1));
    }
    secrets.current = Some(name.clone());
    data.save(&pw, &secrets)?;
    Ok((json!({ "current": name }), format!("{name} is now the current server."), 0))
}

fn status(data: &DataDir, _a: &Args) -> Out {
    let state = State::load(&data.state())?;
    let (files, sent) = state.counts();
    let mut v = json!({ "data_folder": data.root, "files_remembered": files, "sent": sent, "server": null });
    let mut text = format!("Data folder: {}\nFiles remembered: {files}", data.root.display());
    for (dest, n) in &sent {
        text.push_str(&format!("\nSent to {dest}: {n}"));
    }
    if data.has_vault() {
        let (_, secrets) = unlock(data)?;
        if let Some(s) = secrets.current() {
            let signed_in = connect(s).and_then(|srv| srv.me()).is_ok();
            v["server"] = server_json(s, true);
            v["server"]["signed_in"] = json!(signed_in);
            text = format!("Server: {} ({}) {}\n{text}", s.name, s.url, if signed_in { "signed in" } else { "not signed in: sign in again" });
        }
    }
    if v["server"].is_null() {
        text = format!("Server: none signed in\n{text}");
    }
    Ok((v, text, 0))
}

fn summary_text(s: &Summary) -> String {
    format!(
        "Photos {} · Videos {} · Total {} · Already there {} · To transfer {}",
        s.photos,
        s.videos,
        size(s.bytes),
        s.already_there,
        s.to_transfer
    )
}

pub fn size(b: u64) -> String {
    let units = ["bytes", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1000.0 && u < units.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    if u == 0 { format!("{b} bytes") } else { format!("{v:.1} {}", units[u]) }
}

fn status_word(s: &Status) -> (&'static str, Option<String>) {
    match s {
        Status::Waiting => ("waiting", None),
        Status::Active(..) => ("active", None),
        Status::Done => ("done", None),
        Status::AlreadyThere => ("already there", None),
        Status::Failed(r) => ("failed", Some(r.clone())),
    }
}

/// The current saved server, signed in.
pub(crate) fn current_server(data: &DataDir) -> Result<Server, Fail> {
    if !data.has_vault() {
        return Err(Fail(route::NOT_SIGNED_IN.into(), 1));
    }
    let (_, secrets) = unlock(data)?;
    server_of(&secrets)
}

fn server_of(secrets: &Secrets) -> Result<Server, Fail> {
    let saved = secrets.current().ok_or_else(|| Fail(route::NOT_SIGNED_IN.into(), 1))?.clone();
    let s = connect(&saved)?;
    s.me().map_err(|_| Fail(format!("The sign-in to {} has ended. Sign in again with gallery-syncher login.", saved.name), 1))?;
    Ok(s)
}

/// `albums`: the automatic albums the current server's photos suggest; `albums create [--name N]...` makes them
/// (all when no name is given); `albums skip --name N` turns one down for good.
fn auto_albums(data: &DataDir, a: &Args) -> Out {
    let server = current_server(data)?;
    let mut state = State::load(&data.state())?;
    let plan = gs_core::albums::plan(&server, &state)?;
    let named = |p: &gs_core::albums::Planned| a.names.is_empty() || a.names.contains(&p.suggestion.name);
    match a.positional.first().map(String::as_str) {
        None => {
            let text = if plan.is_empty() {
                "No new albums to suggest.".to_string()
            } else {
                plan.iter().map(album_line).collect::<Vec<_>>().join("\n")
            };
            Ok((json!({ "albums": plan }), text, 0))
        }
        Some("create") => {
            let chosen: Vec<_> = plan.iter().filter(|p| named(p)).cloned().collect();
            let ids = gs_core::albums::create(&server, &chosen)?;
            let text = format!("Made or added to {} album{}.", ids.len(), if ids.len() == 1 { "" } else { "s" });
            Ok((json!({ "created": chosen.iter().map(|p| &p.suggestion.name).collect::<Vec<_>>(), "album_ids": ids }), text, 0))
        }
        Some("skip") if !a.names.is_empty() => {
            for n in &a.names {
                state.decline(&format!("immich:{}", server.api), n);
            }
            state.save()?;
            Ok((json!({ "skipped": a.names }), format!("Won't suggest {} again.", a.names.join(", ")), 0))
        }
        Some(other) => Err(usage(format!("albums takes create or skip --name <name>, not \"{other}\"."))),
    }
}

fn album_line(p: &gs_core::albums::Planned) -> String {
    let s = &p.suggestion;
    let what = if p.existing.is_some() { format!("{} new photos for it", p.new_photos) } else { format!("{} photos", p.new_photos) };
    format!("{:?}: {} ({what}, {} to {})", s.kind, s.name, s.first, s.last)
}

fn move_files(data: &DataDir, a: &Args, from: Place, to: Place, scan_only: bool) -> Out {
    let needs_google = matches!(to, Place::GooglePhotos(_));
    // One unlock for both sign-ins, so the Administrator Password is asked for once.
    let secrets = if from.needs_server() || to.needs_server() || needs_google {
        if !data.has_vault() {
            return Err(Fail(if needs_google { route::NOT_SIGNED_IN_GOOGLE } else { route::NOT_SIGNED_IN }.into(), 1));
        }
        Some(unlock(data)?.1)
    } else {
        None
    };
    let server = match &secrets {
        Some(s) if from.needs_server() || to.needs_server() => Some(server_of(s)?),
        _ => None,
    };
    let google = secrets.as_ref().and_then(|s| s.google.clone());
    let source = route::source(&from, server.as_ref())?;
    let dest = route::destination(&to, server.as_ref(), google.as_ref(), &data.scratch())?;
    let state = Arc::new(Mutex::new(State::load(&data.state())?));
    let mut items = transfer::plan(&*source)?;
    if let Some(n) = a.limit {
        items.truncate(n);
        // A Live Photo whose video was cut off goes alone.
        for i in items.iter_mut() {
            if i.asset.live_video.is_some_and(|v| v >= n) {
                i.asset.live_video = None;
            }
        }
    }
    let job = Job::new(items);
    transfer::check(&job, &*source, &*dest, &state)?;
    let mut drops = source.notes();
    drops.extend(dest.drops(&job.items.lock().unwrap().iter().map(|i| i.asset.clone()).collect::<Vec<_>>()));
    if !scan_only {
        let total = route::summarise(&job.items.lock().unwrap()).to_transfer;
        let runner = {
            let (job, source, dest, state, scratch) = (job.clone(), source.clone(), dest.clone(), state.clone(), data.scratch());
            std::thread::spawn(move || transfer::run(job, source, dest, state, scratch))
        };
        let quiet = a.json;
        std::thread::sleep(Duration::from_millis(50));
        while job.running.load(Ordering::Relaxed) || !runner.is_finished() {
            if !quiet && total > 0 {
                let c = job.counts();
                eprint!("\r{} of {total} done, {} failed   ", c[2], c[4]);
            }
            std::thread::sleep(Duration::from_millis(500));
            if runner.is_finished() {
                break;
            }
        }
        let _ = runner.join();
        if !quiet && total > 0 {
            eprintln!();
        }
    }
    state.lock().unwrap().save()?;
    let items = job.items.lock().unwrap().clone();
    let summary = route::summarise(&items);
    let rows: Vec<Value> = items
        .iter()
        .map(|i| {
            let (word, reason) = status_word(&i.status);
            json!({ "name": i.asset.relative, "size": i.asset.size, "kind": format!("{:?}", i.asset.kind).to_lowercase(), "state": word, "reason": reason, "sent_as": i.sent_as })
        })
        .collect();
    let error = job.error.lock().unwrap().clone();
    let mut text = summary_text(&summary);
    if !scan_only {
        text = format!("Done {} · {text}", summary.done);
    }
    for d in &drops {
        text.push_str(&format!("\nNote: {d}"));
    }
    for i in &items {
        if let Status::Failed(r) = &i.status {
            text.push_str(&format!("\nFailed: {}: {r}", i.asset.relative));
        }
    }
    if let Some(e) = &error {
        text.push_str(&format!("\nProblem after the transfer: {e}"));
    }
    let code = if summary.failed > 0 || error.is_some() { 3 } else { 0 };
    Ok((json!({ "summary": summary, "items": rows, "notes": drops, "error": error }), text, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &[&str]) -> Args {
        parse(s.iter().map(|x| x.to_string()).collect()).unwrap()
    }

    #[test]
    fn commands_name_their_route() {
        assert_eq!(route_of(&args(&["upload", "/p"])).ok().unwrap(), (Place::Folder("/p".into()), Place::Immich(vec![])));
        assert_eq!(
            route_of(&args(&["download", "/d", "--album", "A", "--album", "B"])).ok().unwrap(),
            (Place::Immich(vec!["A".into(), "B".into()]), Place::Folder("/d".into()))
        );
        assert_eq!(route_of(&args(&["scan", "/p"])).ok().unwrap().1, Place::Immich(vec![]));
        assert!(route_of(&args(&["transfer", "--from", "immich", "--to", "immich:x"])).is_err());
        assert!(route_of(&args(&["upload"])).is_err());
        assert_eq!(route_of(&args(&["import-takeout", "/t/a.zip", "/t/b.zip"])).ok().unwrap().0, Place::Takeout(vec!["/t/a.zip".into(), "/t/b.zip".into()]));
        assert!(route_of(&args(&["transfer", "--from", "immich", "--to", "takeout:/x.zip"])).is_ok(), "parsed; refused when run");
        assert_eq!(route_of(&args(&["import-apple-export", "/e/Part 1.zip"])).ok().unwrap(), (Place::AppleExport(vec!["/e/Part 1.zip".into()]), Place::Immich(vec![])));
        assert!(route_of(&args(&["import-apple-export"])).is_err());
        assert!(parse(vec!["--email".into()]).is_err());
        assert!(parse(vec!["--bogus".into()]).is_err());
    }

    #[test]
    fn names_and_sizes_read_plainly() {
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1_500_000), "1.5 MB");
    }
}
