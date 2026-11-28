//! Keep on Top on Linux. GNOME on Wayland lets no app keep its own window above others, so the app installs a small
//! GNOME Shell helper of its own (`linux/gnome-extension/`) and asks it over the session bus, as Herb's Download
//! Manager does. GNOME loads a newly installed helper only at the next login: until then Keep on Top stays on as
//! chosen and the window says to log out and back in once; from that login on the app turns the helper on itself.

use std::path::PathBuf;
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedValue, Value};

pub const UUID: &str = "keep-on-top@gallerysyncher.org";
pub const APP_ID: &str = "org.gallerysyncher.app";
const BUS_NAME: &str = "org.gallerysyncher.KeepOnTop";
const OBJECT_PATH: &str = "/org/gallerysyncher/KeepOnTop";
const SHELL: &str = "org.gnome.Shell.Extensions";
const SHELL_PATH: &str = "/org/gnome/Shell/Extensions";
const FILES: [(&str, &str); 2] = [
    ("metadata.json", include_str!("../../linux/gnome-extension/keep-on-top@gallerysyncher.org/metadata.json")),
    ("extension.js", include_str!("../../linux/gnome-extension/keep-on-top@gallerysyncher.org/extension.js")),
];

/// What turning it on or off came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// The helper is installed but GNOME loads it only at the next login.
    NeedsLogin,
    /// No GNOME Shell on this desktop: egui's own request is all there is.
    NotGnome,
    Failed(String),
}

/// Where GNOME looks for a user's extensions (the Flatpak sees the real home folder).
fn helper_folder() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".local/share/gnome-shell/extensions").join(UUID)
}

/// Writes the helper's files where they differ from this build's.
fn install_helper() -> std::io::Result<()> {
    let dir = helper_folder();
    std::fs::create_dir_all(&dir)?;
    for (name, text) in FILES {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            std::fs::write(&path, text)?;
        }
    }
    Ok(())
}

fn set_above(bus: &Connection, on: bool) -> zbus::Result<()> {
    bus.call_method(Some(BUS_NAME), OBJECT_PATH, Some(BUS_NAME), "SetAbove", &(APP_ID, on)).map(|_| ())
}

/// Whether the helper keeps the window above now (for the tests on the Linux machine).
pub fn is_above() -> Option<bool> {
    let bus = Connection::session().ok()?;
    bus.call_method(Some(BUS_NAME), OBJECT_PATH, Some(BUS_NAME), "IsAbove", &(APP_ID,)).ok()?.body().deserialize().ok()
}

/// Keeps the window above others (or stops), installing and turning on the helper when needed. Blocks for up to
/// three seconds: run it off the window's thread.
pub fn apply(on: bool) -> Outcome {
    let bus = match Connection::session() {
        Ok(bus) => bus,
        Err(e) => return Outcome::Failed(e.to_string()),
    };
    if set_above(&bus, on).is_ok() {
        // Keep the helper's files current; a newer one runs from the next login.
        let _ = install_helper();
        return Outcome::Done;
    }
    if !on {
        return Outcome::Done;
    }
    let info: std::collections::HashMap<String, OwnedValue> = match bus.call_method(Some(SHELL), SHELL_PATH, Some(SHELL), "GetExtensionInfo", &(UUID,)).and_then(|m| m.body().deserialize().map_err(Into::into)) {
        Ok(info) => info,
        Err(_) => return Outcome::NotGnome,
    };
    if let Err(e) = install_helper() {
        return Outcome::Failed(format!("The GNOME helper couldn't be installed: {e}."));
    }
    // GNOME only knows extensions it found at login (an empty answer): this one loads at the next.
    let Some(state) = info.get("state").and_then(|v| f64::try_from(v).ok()) else { return Outcome::NeedsLogin };
    // ExtensionState: 3 error, 4 out of date for this GNOME.
    if state == 3.0 || state == 4.0 {
        let why = info.get("error").and_then(|v| match &**v {
            Value::Str(s) if !s.is_empty() => Some(s.to_string()),
            _ => None,
        });
        return Outcome::Failed(match why {
            Some(e) => format!("GNOME couldn't run the Keep on Top helper: {e}."),
            None if state == 4.0 => "GNOME says the Keep on Top helper isn't made for this GNOME version.".into(),
            None => "GNOME couldn't run the Keep on Top helper.".into(),
        });
    }
    let _ = bus.call_method(Some(SHELL), SHELL_PATH, Some(SHELL), "EnableExtension", &(UUID,));
    // The helper takes its name on the bus just after it's turned on: ask again for up to 3 seconds.
    for _ in 0..20 {
        if set_above(&bus, true).is_ok() {
            return Outcome::Done;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Outcome::Failed("The GNOME helper for Keep on Top didn't answer.".into())
}

/// The sheet's title and text for an outcome the user needs to know about; None when it just worked.
pub fn message(outcome: &Outcome) -> Option<(String, String)> {
    match outcome {
        Outcome::Done => None,
        Outcome::NeedsLogin => Some((
            "Log out and back in once to finish Keep on Top".into(),
            "GNOME doesn't let an app keep itself above other windows, so Gallery Syncher has added a small GNOME helper that does. GNOME starts it at your next login; Keep on Top stays on and works from then on.".into(),
        )),
        Outcome::NotGnome => Some(("Keep on Top needs GNOME".into(), "This desktop doesn't let an app keep itself above other windows. Its title bar's menu may have Always on Top.".into())),
        Outcome::Failed(why) => Some(("Keep on Top didn't turn on".into(), why.clone())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helper_names_this_uuid_and_bus_and_goes_where_gnome_looks() {
        assert!(FILES[0].1.contains(&format!("\"uuid\": \"{UUID}\"")));
        assert!(FILES[1].1.contains(&format!("'{BUS_NAME}'")) && FILES[1].1.contains(&format!("'{OBJECT_PATH}'")));
        assert!(helper_folder().ends_with(format!(".local/share/gnome-shell/extensions/{UUID}")));
    }

    #[test]
    fn only_a_plain_success_says_nothing() {
        assert_eq!(message(&Outcome::Done), None);
        assert!(message(&Outcome::NeedsLogin).unwrap().0.contains("Log out"));
        assert_eq!(message(&Outcome::Failed("x".into())).unwrap().1, "x");
    }
}
