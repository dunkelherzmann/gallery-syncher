//! Gallery Syncher: the command line and the window over the shared core.

pub mod cli;
pub mod guide;
#[cfg(target_os = "linux")]
pub mod keep_on_top;
pub mod mcp;
pub mod theme;
pub mod thumbs;
pub mod ui;
pub mod window;

pub const APP_NAME: &str = "Gallery Syncher";
pub const VERSION: &str = env!("GS_VERSION");
pub const TAGLINE: &str = "Moves photos and videos, with their metadata, between a folder, Immich, iCloud Photos and Google Photos.";
pub const AUTHOR: &str = "dunkelherzmann";
pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon-256.png");

/// Opens an address (or a file) in the system's browser. `GALLERY_SYNCHER_NO_BROWSER` opens nothing (tests, and
/// machines with no browser, where the address is shown instead).
pub fn open_in_browser(url: &str) {
    if std::env::var_os("GALLERY_SYNCHER_NO_BROWSER").is_some() {
        return;
    }
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(all(not(target_os = "macos"), not(windows)))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

/// Keep on Top also floats the window over other apps' full-screen windows and on every desktop.
#[cfg(target_os = "macos")]
pub fn float_over_full_screen(on: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSWindowCollectionBehavior};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let floating = NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::CanJoinAllSpaces;
    for window in app.windows().iter() {
        let behavior = window.collectionBehavior();
        window.setCollectionBehavior(if on { behavior | floating } else { behavior & !floating });
    }
}
