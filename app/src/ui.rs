//! The window (design/layout.md): the header row with the server picker, 📌 and ☰; the route row; the notice
//! line; the scan summary; the list bar; the transfer list; the footer; and the sheets. A thin layer over the core:
//! the reading, hashing and sending run on other threads through `gs_core::transfer`.

use crate::{cli::size, theme, APP_NAME, AUTHOR, ICON_PNG, TAGLINE, VERSION};
use egui::{pos2, vec2, Align, Align2, Button, Color32, FontId, Key, KeyboardShortcut, Layout, Modifiers, RichText, Sense, Stroke};
use gs_core::immich::{normalise_url, Album, Server};
use gs_core::route::{self, Place, Summary};
use gs_core::state::State;
use gs_core::google::{Endpoints, SignIn};
use gs_core::store::{DataDir, GoogleAccount, GoogleClient, SavedServer, Secrets};
use gs_core::transfer::{self, Destination, Job, Source, Status};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MIN_WIDTH: f32 = 900.0;
pub const MIN_HEIGHT: f32 = 560.0;

const START: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Enter);
const PAUSE: KeyboardShortcut = KeyboardShortcut::new(Modifiers { alt: true, ..Modifiers::COMMAND }, Key::P);
const CANCEL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::Escape);
const RETRY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
const CLEAR: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::K);
/// Sort the list by a column: ⌃⌥⌘1–4 as Finder's Sort By, Ctrl+Alt+1–4 off the Mac.
const SORT_MODS: Modifiers = Modifiers { ctrl: true, alt: true, ..Modifiers::COMMAND };
const SORT_KEYS: [KeyboardShortcut; 4] = [
    KeyboardShortcut::new(SORT_MODS, Key::Num1),
    KeyboardShortcut::new(SORT_MODS, Key::Num2),
    KeyboardShortcut::new(SORT_MODS, Key::Num3),
    KeyboardShortcut::new(SORT_MODS, Key::Num4),
];
/// Clear's hover text, on the button and in the menu.
const CLEAR_HOVER: &str = "Empty the list and forget the source, to start again. No files are touched.";
const DESELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers { shift: true, ..Modifiers::COMMAND }, Key::A);
#[cfg(not(target_os = "linux"))]
const KEEP_ON_TOP: KeyboardShortcut = KeyboardShortcut::new(Modifiers { alt: true, ..Modifiers::COMMAND }, Key::T);
/// Ubuntu opens a terminal on Ctrl+Alt+T, so Linux uses Ctrl+Shift+T.
#[cfg(target_os = "linux")]
const KEEP_ON_TOP: KeyboardShortcut = KeyboardShortcut::new(Modifiers { shift: true, ..Modifiers::COMMAND }, Key::T);
const SETTINGS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
/// The footer when Google Photos is chosen with no Google sign-in; the notice line has the Sign In… button.
const GOOGLE_SIGN_IN: &str = "Sign in to Google to start";
const GOOGLE_NOTICE: &str = "Not signed in to Google. Sign in to send to Google Photos.";
const DRIVE_NOTICE: &str = "Not signed in to Google. Sign in to send to Google Drive.";
/// The footer's short line when iCloud Photos is chosen on Windows without iCloud for Windows.
const ICLOUD_MISSING: &str = "iCloud for Windows isn't set up on this PC.";

/// Help: ⌘? on the Mac, F1 on Windows and Linux (each system's own key for it).
#[cfg(target_os = "macos")]
const HELP: KeyboardShortcut = KeyboardShortcut::new(Modifiers { shift: true, ..Modifiers::COMMAND }, Key::Slash);
#[cfg(not(target_os = "macos"))]
const HELP: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F1);
/// Quit: ⌘Q on the Mac, Ctrl+Q on Linux; Windows closes with its own Alt+F4, so Exit has no key of ours.
#[cfg(not(windows))]
const QUIT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Q);
/// The last item of the ☰ menu: each system's own word for leaving the app.
#[cfg(target_os = "macos")]
const QUIT_LABEL: &str = "Quit Gallery Syncher";
#[cfg(windows)]
const QUIT_LABEL: &str = "Exit";
#[cfg(all(not(target_os = "macos"), not(windows)))]
const QUIT_LABEL: &str = "Quit";
const OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const OPEN_DEST: KeyboardShortcut = KeyboardShortcut::new(Modifiers { shift: true, ..Modifiers::COMMAND }, Key::O);

/// Where the photos and videos come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    Folder,
    Photos,
    /// Apple's data export of iCloud Photos, where there is no Photos library (Linux, Windows; spec 3.3).
    AppleExport,
    Takeout,
    Immich,
}

impl SourceKind {
    /// The From list: iCloud Photos is the Photos library on the Mac, the iCloud for Windows folder or Apple's export
    /// on Windows, and Apple's export on Linux.
    #[cfg(target_os = "macos")]
    pub const ALL: &[SourceKind] = &[SourceKind::Folder, SourceKind::Photos, SourceKind::Takeout, SourceKind::Immich];
    #[cfg(windows)]
    pub const ALL: &[SourceKind] = &[SourceKind::Folder, SourceKind::Photos, SourceKind::AppleExport, SourceKind::Takeout, SourceKind::Immich];
    #[cfg(not(any(target_os = "macos", windows)))]
    pub const ALL: &[SourceKind] = &[SourceKind::Folder, SourceKind::AppleExport, SourceKind::Takeout, SourceKind::Immich];
    fn label(self) -> &'static str {
        match self {
            SourceKind::Folder => "Folder",
            SourceKind::Photos => "iCloud Photos",
            SourceKind::AppleExport => "Apple Export",
            SourceKind::Takeout => "Google Takeout",
            SourceKind::Immich => "Immich",
        }
    }
}

/// Where they go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DestKind {
    Immich,
    Photos,
    Folder,
    Google,
    Drive,
}

impl DestKind {
    /// The To list. Linux can't write into iCloud Photos (spec 3.3), so it isn't offered there.
    #[cfg(not(target_os = "linux"))]
    pub const ALL: &[DestKind] = &[DestKind::Immich, DestKind::Photos, DestKind::Google, DestKind::Drive, DestKind::Folder];
    #[cfg(target_os = "linux")]
    pub const ALL: &[DestKind] = &[DestKind::Immich, DestKind::Google, DestKind::Drive, DestKind::Folder];
    fn label(self) -> &'static str {
        match self {
            DestKind::Immich => "Immich",
            DestKind::Photos => "iCloud Photos",
            DestKind::Folder => "Folder",
            DestKind::Google => "Google Photos",
            DestKind::Drive => "Google Drive",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// What the app remembers about the window between runs (`settings.json` in the data folder).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub keep_on_top: bool,
    pub appearance: Appearance,
    pub from: SourceKind,
    pub to: DestKind,
    pub from_folder: Option<PathBuf>,
    /// Files and folders dropped on the window, read as one source in place of `from_folder`.
    pub from_items: Vec<PathBuf>,
    pub to_folder: Option<PathBuf>,
    /// The Takeout archives (or unpacked folder) chosen on this computer.
    pub takeout: Vec<PathBuf>,
    /// The parts of Apple's export (`.zip` files) or the folder they unpack to.
    pub apple_export: Vec<PathBuf>,
    /// From iCloud Photos: also send the original of each edited photo (off by default; spec 3.2).
    pub edited_originals: bool,
    /// To Google Photos: one album for everything; none means albums named as at the source.
    pub google_album: Option<String>,
    /// The list's order; none keeps the source's order.
    pub sort: Option<Sort>,
}

/// A column the list can be sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SortColumn {
    Name,
    Size,
    State,
    Date,
}

impl SortColumn {
    pub const ALL: [SortColumn; 4] = [SortColumn::Name, SortColumn::Size, SortColumn::State, SortColumn::Date];
    fn label(self) -> &'static str {
        match self {
            SortColumn::Name => "Name",
            SortColumn::Size => "Size",
            SortColumn::State => "State",
            SortColumn::Date => "Date",
        }
    }
}

/// The list's order: a column, A to Z (smallest, oldest first) or the other way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub column: SortColumn,
    pub descending: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { keep_on_top: false, appearance: Appearance::System, from: SourceKind::Folder, to: DestKind::Immich, from_folder: None, from_items: Vec::new(), to_folder: None, takeout: Vec::new(), apple_export: Vec::new(), edited_originals: false, google_album: None, sort: None }
    }
}

/// The list's state filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Waiting,
    Active,
    Done,
    AlreadyThere,
    Failed,
}

impl Filter {
    const ALL: [Filter; 6] = [Filter::All, Filter::Waiting, Filter::Active, Filter::Done, Filter::AlreadyThere, Filter::Failed];
    fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Waiting => "Waiting",
            Filter::Active => "Active",
            Filter::Done => "Done",
            Filter::AlreadyThere => "Already there",
            Filter::Failed => "Failed",
        }
    }
    fn keeps(self, s: &Status) -> bool {
        match self {
            Filter::All => true,
            Filter::Waiting => *s == Status::Waiting,
            Filter::Active => matches!(s, Status::Active(..)),
            Filter::Done => *s == Status::Done,
            Filter::AlreadyThere => *s == Status::AlreadyThere,
            Filter::Failed => matches!(s, Status::Failed(_)),
        }
    }
}

/// The header's server picker, by what is known of the current server.
#[derive(Clone, Debug, PartialEq)]
pub enum ServerState {
    /// Saved servers exist but the vault isn't open.
    Locked,
    NoServer,
    Connecting(String),
    SignedIn(String),
    /// The saved sign-in no longer works, or the server didn't answer.
    Lost(String, String),
}

/// The Sign In sheet's server check.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    NotYet,
    Checking,
    Found(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignInForm {
    pub url: String,
    pub email: String,
    pub password: String,
    pub name: String,
    pub trust: bool,
    pub check: Check,
    /// The address the check was made for.
    pub checked: String,
    /// A refused login, shown under Password.
    pub error: Option<String>,
    pub busy: bool,
}

impl Default for SignInForm {
    fn default() -> Self {
        SignInForm { url: String::new(), email: String::new(), password: String::new(), name: String::new(), trust: false, check: Check::NotYet, checked: String::new(), error: None, busy: false }
    }
}

/// The sheet over the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    None,
    /// Unlock the vault, or choose its Administrator Password (`creating`). `then` is a sign-in waiting to be saved.
    Password { creating: bool, password: String, again: String, error: Option<String>, then: Option<SavedServer> },
    SignIn(SignInForm),
    Servers,
    Settings,
    About,
    Help,
    /// Restore App Data from this file, after asking.
    Restore(PathBuf),
    Message(String, String),
    /// Google Account…: the user's own Google Cloud client and the Google sign-in.
    GoogleAccount(GoogleSheet),
}

/// The Google Account sheet's own lines (design/layout.md, Google Account sheet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoogleSheet {
    /// A file that isn't a Desktop client: the error line under the client box, until the next import.
    pub file_error: Option<String>,
    /// Why there is no sign-in: Google ended it, or the sign-in failed.
    pub ended: Option<String>,
}

/// What the Google Account sheet was asked to do while the saved sign-ins were locked: done once they are open.
#[derive(Clone, Debug, PartialEq)]
enum GoogleAfterUnlock {
    Import(GoogleClient),
    SignIn,
}

/// A Google sign-in waiting for the browser.
struct GoogleWait {
    url: String,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<GoogleAccount, String>>,
}

/// What a button on the Google Account sheet asked for.
enum GoogleAct {
    Pick,
    Import(PathBuf),
    SignIn,
    CopyLink,
    Cancel,
    SignOut,
    Guide,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    ChooseSource,
    ChooseDestination,
    Start,
    PauseResume,
    Cancel,
    Clear,
    RetryFailed,
    SelectAll,
    DeselectAll,
    Find,
    KeepOnTop,
    SignIn,
    SignOut(String),
    UseServer(String),
    Unlock,
    Servers,
    GoogleAccount,
    Settings,
    BackUp,
    Restore,
    Help,
    About,
    Quit,
    Appear(Appearance),
    /// Sort by this column; again on the same column turns the order round.
    SortBy(SortColumn),
}

/// Where a scan or transfer stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// Nothing chosen yet, or the route can't be read (the reason).
    Idle(Option<String>),
    Reading,
    Ready,
    Running,
    /// The transfer ended; the problem that stopped it, if one did.
    Finished(Option<String>),
}

/// The scan's or the transfer's shared pieces.
pub struct Work {
    pub job: Arc<Job>,
    pub source: Option<Arc<dyn Source>>,
    pub dest: Option<Arc<dyn Destination>>,
    /// Done count when Start was pressed, and how many were to go.
    pub started: (usize, usize),
    /// The source as soon as it exists, so the footer can say how far its reading has got.
    pub reading: Arc<Mutex<Option<Arc<dyn Source>>>>,
}

/// A server signed in to, with its albums, or why not.
type Connected = Result<(Server, Vec<Album>), String>;

type ScanResult = Result<(Arc<dyn Source>, Arc<dyn Destination>), String>;

enum SignInReply {
    Checked(String, Result<String, String>),
    LoggedIn(Result<SavedServer, String>),
}

pub struct AppState {
    pub data: DataDir,
    /// Windows: where iCloud for Windows keeps iCloud Photos, or why it can't be used (the tests set their own).
    pub icloud_check: fn() -> Result<PathBuf, String>,
    pub settings: Settings,
    /// The open vault: its password and what it holds.
    pub vault: Option<(String, Secrets)>,
    pub server: Option<Server>,
    pub server_state: ServerState,
    pub albums: Vec<Album>,
    /// Album names chosen when From is Immich; empty means all.
    pub chosen_albums: Vec<String>,
    pub dialog: Dialog,
    pub filter: Filter,
    pub find: String,
    pub phase: Phase,
    pub work: Option<Work>,
    pub state: Option<Arc<Mutex<State>>>,
    /// Set when the route changed: a new scan starts on the next frame.
    pub rescan: bool,
    focus_find: bool,
    window_on_top: Option<bool>,
    appearance_set: Option<Appearance>,
    connect_rx: Option<Receiver<Connected>>,
    scan_rx: Option<Receiver<ScanResult>>,
    sign_in_rx: Option<Receiver<SignInReply>>,
    runner: Option<std::thread::JoinHandle<()>>,
    /// Bytes moved, sampled every half second, for the speed and time left.
    pub speed: VecDeque<(Instant, u64)>,
    /// The clock the speed is measured by (the tests hold it still).
    pub clock: fn() -> Instant,
    /// The app icon for the About sheet, made once.
    icon: Option<egui::TextureHandle>,
    /// The version About shows (the tests fix it, as it changes with every commit).
    pub version: &'static str,
    /// Put the focus in "Type it again" once (after "The two passwords differ.").
    pub focus_second: bool,
    google_wait: Option<GoogleWait>,
    /// Whether Google still takes the sign-in, checked when the Google Account sheet opens: the refusal, if any.
    google_check_rx: Option<Receiver<Option<String>>>,
    google_after_unlock: Option<GoogleAfterUnlock>,
    /// The list's hover previews.
    pub thumbs: crate::thumbs::Thumbs,
}

impl AppState {
    pub fn new(ctx: &egui::Context, data: DataDir) -> Self {
        theme::install(ctx);
        AppState {
            data,
            icloud_check: gs_core::icloud_folder::this_pc,
            settings: Settings::default(),
            vault: None,
            server: None,
            server_state: ServerState::NoServer,
            albums: Vec::new(),
            chosen_albums: Vec::new(),
            dialog: Dialog::None,
            filter: Filter::All,
            find: String::new(),
            phase: Phase::Idle(None),
            work: None,
            state: None,
            rescan: false,
            focus_find: false,
            window_on_top: None,
            // eframe follows the system to begin with; only a different choice is sent.
            appearance_set: Some(Appearance::System),
            connect_rx: None,
            scan_rx: None,
            sign_in_rx: None,
            runner: None,
            speed: VecDeque::new(),
            clock: Instant::now,
            icon: None,
            version: VERSION,
            focus_second: false,
            google_wait: None,
            google_check_rx: None,
            google_after_unlock: None,
            thumbs: Default::default(),
        }
    }

    fn settings_file(&self) -> PathBuf {
        self.data.root.join("settings.json")
    }

    /// Reads the settings and the state file, and asks for the Administrator Password when saved servers exist.
    pub fn load(&mut self) {
        if let Ok(bytes) = std::fs::read(self.settings_file()) {
            if let Ok(s) = serde_json::from_slice(&bytes) {
                self.settings = s;
            }
        }
        match State::load(&self.data.state()) {
            Ok(s) => self.state = Some(Arc::new(Mutex::new(s))),
            Err(e) => self.phase = Phase::Idle(Some(e)),
        }
        if self.data.has_vault() {
            self.server_state = ServerState::Locked;
            self.dialog = Dialog::Password { creating: false, password: String::new(), again: String::new(), error: None, then: None };
        }
        self.rescan = true;
    }

    fn save_settings(&self) {
        let _ = std::fs::create_dir_all(&self.data.root);
        if let Ok(bytes) = serde_json::to_vec_pretty(&self.settings) {
            let _ = std::fs::write(self.settings_file(), bytes);
        }
    }

    fn running(&self) -> bool {
        self.phase == Phase::Running
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.appearance_set != Some(self.settings.appearance) {
            self.appearance_set = Some(self.settings.appearance);
            ctx.set_theme(match self.settings.appearance {
                Appearance::System => egui::ThemePreference::System,
                Appearance::Light => egui::ThemePreference::Light,
                Appearance::Dark => egui::ThemePreference::Dark,
            });
        }
        if self.window_on_top != Some(self.settings.keep_on_top) {
            // Sent once per change: a viewport command every frame would keep the window redrawing.
            self.window_on_top = Some(self.settings.keep_on_top);
            let level = if self.settings.keep_on_top { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            #[cfg(target_os = "macos")]
            crate::float_over_full_screen(self.settings.keep_on_top);
        }
        self.poll();
        if self.rescan && !self.running() {
            self.rescan = false;
            self.scan();
        }

        let mut command: Option<Command> = None;
        if self.dialog == Dialog::None {
            let typing = ctx.egui_wants_keyboard_input();
            ctx.input_mut(|input| {
                let mut keys = vec![(PAUSE, Command::PauseResume), (RETRY, Command::RetryFailed), (FIND, Command::Find), (KEEP_ON_TOP, Command::KeepOnTop), (SETTINGS, Command::Settings), (HELP, Command::Help), (OPEN, Command::ChooseSource), (OPEN_DEST, Command::ChooseDestination), (DESELECT_ALL, Command::DeselectAll), (CLEAR, Command::Clear)];
                keys.extend(SORT_KEYS.into_iter().zip(SortColumn::ALL).map(|(k, c)| (k, Command::SortBy(c))));
                if !typing {
                    keys.extend([(START, Command::Start), (CANCEL, Command::Cancel), (SELECT_ALL, Command::SelectAll)]);
                }
                #[cfg(not(windows))]
                keys.push((QUIT, Command::Quit));
                for (shortcut, value) in keys {
                    if input.consume_shortcut(&shortcut) {
                        command = Some(value);
                    }
                }
            });
            // Files and folders dropped on the window become the source.
            let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
            if !dropped.is_empty() && !self.running() {
                self.dropped(dropped);
            }
        }

        let palette = theme::of(ui);
        let frame = |fill: Color32| egui::Frame::new().fill(fill);
        egui::Panel::top("header").frame(frame(palette.bar).inner_margin(egui::Margin::symmetric(14, 10))).show(ui, |ui| self.header(ui, &mut command));
        egui::Panel::bottom("footer").frame(frame(palette.bar).inner_margin(egui::Margin::symmetric(14, 10))).show(ui, |ui| self.footer(ui, &mut command));
        egui::CentralPanel::default().frame(frame(palette.content).inner_margin(egui::Margin::symmetric(14, 10))).show(ui, |ui| {
            self.route_row(ui, &mut command);
            let icloud_chosen = self.settings.from == SourceKind::Photos || self.settings.to == DestKind::Photos;
            let icloud_missing = if cfg!(windows) && icloud_chosen { (self.icloud_check)().err() } else { None };
            if let Some(why) = icloud_missing {
                // Windows without iCloud for Windows: the whole reason, with how to set it up, wrapped.
                ui.add_space(4.0);
                notice_line(ui, &why);
            } else if self.settings.from == SourceKind::Photos && cfg!(windows) {
                // iCloud for Windows has no edited originals to offer: the notice alone.
                ui.add_space(4.0);
                let extra = self.notice().map(|n| format!(" {n}")).unwrap_or_default();
                notice_line(ui, &format!("Files kept only in iCloud are downloaded first.{extra}"));
            } else if self.settings.from == SourceKind::Photos {
                // The iCloud notice, with its one option (design/layout.md, notice line).
                ui.add_space(4.0);
                let mut extra = self.notice().map(|n| format!(" {n}")).unwrap_or_default();
                extra.insert_str(0, "Originals kept only in iCloud are downloaded first.");
                let mut on = self.settings.edited_originals;
                notice_with_option(ui, &extra, "Also upload originals of edited photos", &mut on, "Also upload the original of each edited photo, beside the edited one.", !self.running());
                if on != self.settings.edited_originals {
                    self.settings.edited_originals = on;
                    self.route_changed();
                }
            } else if matches!(&self.phase, Phase::Idle(Some(e)) if e == GOOGLE_SIGN_IN) {
                // To Google Photos with no sign-in: the notice line with its one button (design/to-google-signed-out).
                ui.add_space(4.0);
                let words = if self.settings.to == DestKind::Drive { DRIVE_NOTICE } else { GOOGLE_NOTICE };
                if notice_with_button(ui, words, "Sign In…", "Open Google Account… to import your client or sign in.") {
                    command = Some(Command::GoogleAccount);
                }
            } else if let Some(notice) = self.notice() {
                ui.add_space(4.0);
                notice_line(ui, &notice);
            }
            ui.add_space(6.0);
            self.summary(ui);
            ui.add_space(6.0);
            self.list_bar(ui, &mut command);
            ui.add_space(6.0);
            self.list(ui, &mut command);
        });
        self.dialogs(ui, &mut command);
        if command == Some(Command::Quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if let Some(c) = command {
            self.run(c);
        }
        if self.busy() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }

    /// True while anything runs on another thread.
    fn busy(&self) -> bool {
        self.connect_rx.is_some() || self.scan_rx.is_some() || self.sign_in_rx.is_some() || self.google_wait.is_some() || self.google_check_rx.is_some() || self.running() || self.phase == Phase::Reading
    }

    /// Picks up what the other threads finished.
    fn poll(&mut self) {
        if let Some(rx) = &self.connect_rx {
            if let Ok(r) = rx.try_recv() {
                self.connect_rx = None;
                let name = self.vault.as_ref().and_then(|(_, s)| s.current.clone()).unwrap_or_default();
                match r {
                    Ok((server, albums)) => {
                        self.server = Some(server);
                        self.albums = albums;
                        self.server_state = ServerState::SignedIn(name);
                    }
                    Err(e) => {
                        self.server = None;
                        self.server_state = ServerState::Lost(name, e);
                    }
                }
                self.route_changed();
            }
        }
        if let Some(rx) = &self.scan_rx {
            if let Ok(r) = rx.try_recv() {
                self.scan_rx = None;
                match (r, self.work.as_mut()) {
                    (Ok((source, dest)), Some(work)) => {
                        work.source = Some(source);
                        work.dest = Some(dest);
                        self.phase = Phase::Ready;
                    }
                    (Err(e), _) => self.phase = Phase::Idle(Some(e)),
                    _ => {}
                }
            }
        }
        if let Some(rx) = &self.sign_in_rx {
            if let Ok(reply) = rx.try_recv() {
                self.sign_in_rx = None;
                self.signed_in(reply);
            }
        }
        self.poll_google();
        if self.running() && self.runner.as_ref().is_some_and(|r| r.is_finished()) {
            self.runner = None;
            let error = self.work.as_ref().and_then(|w| w.job.error.lock().unwrap().clone());
            self.phase = Phase::Finished(error);
        }
        if let Some(work) = &self.work {
            let bytes = work.job.bytes.load(Ordering::Relaxed);
            let now = (self.clock)();
            if self.speed.back().is_none_or(|(t, _)| now.duration_since(*t) > Duration::from_millis(500)) {
                self.speed.push_back((now, bytes));
                while self.speed.len() > 20 {
                    self.speed.pop_front();
                }
            }
        }
    }

    /// The route as the core reads it, or why it can't be read yet.
    fn places(&self) -> Result<(Place, Place), Option<String>> {
        let from = match self.settings.from {
            SourceKind::Folder if !self.settings.from_items.is_empty() => Place::Files(self.settings.from_items.clone()),
            SourceKind::Folder => Place::Folder(self.settings.from_folder.clone().ok_or(None)?),
            SourceKind::Immich => Place::Immich(self.chosen_albums.clone()),
            SourceKind::Takeout if self.settings.takeout.is_empty() => return Err(None),
            SourceKind::Takeout => Place::Takeout(self.settings.takeout.clone()),
            SourceKind::Photos => Place::Photos(self.settings.edited_originals),
            SourceKind::AppleExport if self.settings.apple_export.is_empty() => return Err(None),
            SourceKind::AppleExport => Place::AppleExport(self.settings.apple_export.clone()),
        };
        let to = match self.settings.to {
            DestKind::Folder => Place::Folder(self.settings.to_folder.clone().ok_or(None)?),
            DestKind::Immich => Place::Immich(vec![]),
            DestKind::Photos => Place::Photos(false),
            DestKind::Google | DestKind::Drive => {
                // Read from disk: the command line may have signed in since the vault was unlocked here.
                let Some((pw, _)) = &self.vault else {
                    let what = self.settings.to.label();
                    return Err(Some(if self.data.has_vault() { format!("Unlock the saved sign-ins to use {what}.") } else { GOOGLE_SIGN_IN.into() }));
                };
                if self.data.open(pw).ok().and_then(|s| s.google).is_none() {
                    return Err(Some(GOOGLE_SIGN_IN.into()));
                }
                if self.settings.to == DestKind::Drive { Place::GoogleDrive } else { Place::GooglePhotos(self.settings.google_album.clone()) }
            }
        };
        if cfg!(windows) && (from.same_kind(&Place::Photos(false)) || to.same_kind(&Place::Photos(false))) && (self.icloud_check)().is_err() {
            // The notice line says why and how to set it up (icloud_notice).
            return Err(Some(ICLOUD_MISSING.to_string()));
        }
        if (from.needs_server() || to.needs_server()) && self.server.is_none() {
            return Err(Some(match &self.server_state {
                ServerState::Connecting(_) => "Connecting to the server…".to_string(),
                ServerState::Locked => "Unlock the saved servers to use Immich.".to_string(),
                _ => "Sign in to an Immich server to use it.".to_string(),
            }));
        }
        Ok((from, to))
    }

    /// Files and folders dropped on the window: on Google Takeout or Apple Export, archives and unpacked folders are
    /// that export; anything else becomes the source as it is, one folder as the folder to read.
    fn dropped(&mut self, items: Vec<PathBuf>) {
        let all = |exts: &[&str]| items.iter().all(|p| p.is_dir() || exts.iter().any(|e| p.to_string_lossy().to_lowercase().ends_with(e)));
        if self.settings.from == SourceKind::Takeout && all(&[".zip", ".tgz", ".tar.gz"]) {
            self.settings.takeout = items;
        } else if self.settings.from == SourceKind::AppleExport && all(&[".zip"]) {
            self.settings.apple_export = items;
        } else {
            self.settings.from = SourceKind::Folder;
            match items.as_slice() {
                [one] if one.is_dir() => {
                    self.settings.from_folder = Some(one.clone());
                    self.settings.from_items.clear();
                }
                _ => self.settings.from_items = items,
            }
        }
        self.route_changed();
    }

    fn route_changed(&mut self) {
        self.save_settings();
        self.rescan = true;
    }

    /// Reads the source and checks what the destination has, on another thread.
    fn scan(&mut self) {
        if let Some(w) = &self.work {
            w.job.cancelled.store(true, Ordering::Relaxed);
        }
        self.work = None;
        self.speed.clear();
        let Some(state) = self.state.clone() else { return };
        let (from, to) = match self.places() {
            Ok(p) => p,
            Err(why) => {
                self.phase = Phase::Idle(why);
                return;
            }
        };
        if from.same_kind(&to) && !matches!(from, Place::Folder(_)) {
            self.phase = Phase::Idle(Some("The source and the destination are the same place.".into()));
            return;
        }
        let job = Job::new(Vec::new());
        let reading = Arc::new(Mutex::new(None));
        self.work = Some(Work { job: job.clone(), source: None, dest: None, started: (0, 0), reading: reading.clone() });
        self.phase = Phase::Reading;
        let (tx, rx) = channel();
        self.scan_rx = Some(rx);
        let server = self.server.clone();
        let google = self.vault.as_ref().and_then(|(pw, _)| self.data.open(pw).ok()).and_then(|s| s.google);
        let scratch = self.data.scratch();
        std::thread::spawn(move || {
            let r = (|| -> ScanResult {
                let source = route::source(&from, server.as_ref())?;
                *reading.lock().unwrap() = Some(source.clone());
                let dest = route::destination(&to, server.as_ref(), google.as_ref(), &scratch)?;
                let items = transfer::plan(&*source)?;
                *job.items.lock().unwrap() = items;
                transfer::check(&job, &*source, &*dest, &state)?;
                Ok((source, dest))
            })();
            let _ = tx.send(r);
        });
    }

    fn summary_now(&self) -> Option<Summary> {
        self.work.as_ref().map(|w| route::summarise(&w.job.items.lock().unwrap()))
    }

    pub fn run(&mut self, command: Command) {
        match command {
            Command::ChooseSource if self.settings.from == SourceKind::Takeout => {
                if !self.running() {
                    // The Mac's panel can take the archives or an unpacked Takeout folder; the others take archives
                    // (a folder is dropped on the window there).
                    #[cfg(target_os = "macos")]
                    let picked = rfd::FileDialog::new().set_title("Choose the Takeout archives or folder").pick_files_or_folders();
                    #[cfg(not(target_os = "macos"))]
                    let picked = rfd::FileDialog::new().set_title("Choose the Takeout archives").add_filter("Takeout archives", &["zip", "tgz", "gz"]).pick_files();
                    if let Some(files) = picked.filter(|f| !f.is_empty()) {
                        self.settings.takeout = files;
                        self.route_changed();
                    }
                }
            }
            Command::ChooseSource if self.settings.from == SourceKind::AppleExport => {
                if !self.running() {
                    let picked = rfd::FileDialog::new().set_title("Choose the parts of Apple's export").add_filter("Apple's export", &["zip"]).pick_files();
                    if let Some(files) = picked.filter(|f| !f.is_empty()) {
                        self.settings.apple_export = files;
                        self.route_changed();
                    }
                }
            }
            Command::ChooseSource => {
                if !self.running() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Choose the folder to read").pick_folder() {
                        self.settings.from = SourceKind::Folder;
                        self.settings.from_folder = Some(dir);
                        self.settings.from_items.clear();
                        self.route_changed();
                    }
                }
            }
            Command::ChooseDestination => {
                if !self.running() {
                    if let Some(dir) = rfd::FileDialog::new().set_title("Choose the folder to save into").pick_folder() {
                        self.settings.to = DestKind::Folder;
                        self.settings.to_folder = Some(dir);
                        self.route_changed();
                    }
                }
            }
            Command::Start => self.start(),
            Command::SortBy(column) => {
                let descending = self.settings.sort.is_some_and(|s| s.column == column && !s.descending);
                self.settings.sort = Some(Sort { column, descending });
                self.save_settings();
            }
            Command::PauseResume => {
                if let (true, Some(w)) = (self.running(), &self.work) {
                    let p = !w.job.paused.load(Ordering::Relaxed);
                    w.job.paused.store(p, Ordering::Relaxed);
                }
            }
            Command::Cancel => {
                if let (true, Some(w)) = (self.running(), &self.work) {
                    w.job.cancelled.store(true, Ordering::Relaxed);
                    w.job.paused.store(false, Ordering::Relaxed);
                }
            }
            Command::Clear => {
                if self.can_clear() {
                    // Back to the first look: no source, an empty list; the destination stays.
                    self.settings.from = SourceKind::Folder;
                    self.settings.from_folder = None;
                    self.settings.from_items.clear();
                    self.settings.takeout.clear();
                    self.settings.apple_export.clear();
                    self.save_settings();
                    self.work = None;
                    self.scan_rx = None;
                    self.phase = Phase::Idle(None);
                    self.find.clear();
                    self.filter = Filter::All;
                }
            }
            Command::RetryFailed => {
                if let Some(w) = &self.work {
                    for i in w.job.items.lock().unwrap().iter_mut() {
                        if matches!(i.status, Status::Failed(_)) {
                            i.status = Status::Waiting;
                            i.selected = true;
                        }
                    }
                    if matches!(self.phase, Phase::Finished(_)) {
                        self.phase = Phase::Ready;
                    }
                }
            }
            Command::SelectAll | Command::DeselectAll => {
                if let Some(w) = &self.work {
                    let on = command == Command::SelectAll;
                    for i in w.job.items.lock().unwrap().iter_mut() {
                        i.selected = on;
                    }
                }
            }
            Command::Find => self.focus_find = true,
            Command::KeepOnTop => {
                self.settings.keep_on_top = !self.settings.keep_on_top;
                self.save_settings();
            }
            Command::SignIn => self.dialog = Dialog::SignIn(SignInForm::default()),
            Command::SignOut(name) => self.sign_out(&name),
            Command::UseServer(name) => {
                if let Some((pw, secrets)) = &mut self.vault {
                    secrets.current = Some(name);
                    let _ = self.data.save_keeping_google(pw, secrets);
                    self.connect_current();
                }
            }
            Command::Unlock => self.dialog = Dialog::Password { creating: false, password: String::new(), again: String::new(), error: None, then: None },
            Command::Servers => self.dialog = Dialog::Servers,
            Command::GoogleAccount => self.open_google(),
            Command::Settings => self.dialog = Dialog::Settings,
            Command::Help => self.dialog = Dialog::Help,
            Command::About => self.dialog = Dialog::About,
            // The window closes it (`update` sends ViewportCommand::Close); nothing to do here.
            Command::Quit => {}
            Command::BackUp => {
                if let Some(file) = rfd::FileDialog::new().set_title("Back Up App Data").set_file_name("Gallery Syncher backup.gsbackup").save_file() {
                    self.dialog = match self.data.back_up(&file) {
                        Ok(()) => Dialog::Message("Backed up".into(), format!("The app’s data was saved to {}. The saved servers in it stay locked with your Administrator Password.", file.display())),
                        Err(e) => Dialog::Message("Not backed up".into(), e),
                    };
                }
            }
            Command::Restore => {
                if let Some(file) = rfd::FileDialog::new().set_title("Restore App Data").pick_file() {
                    self.dialog = Dialog::Restore(file);
                }
            }
            Command::Appear(a) => {
                self.settings.appearance = a;
                self.save_settings();
            }
        }
    }

    fn start(&mut self) {
        let Some(state) = self.state.clone() else { return };
        if !matches!(self.phase, Phase::Ready | Phase::Finished(_)) {
            return;
        }
        let Some(w) = &mut self.work else { return };
        let (Some(source), Some(dest)) = (w.source.clone(), w.dest.clone()) else { return };
        let s = route::summarise(&w.job.items.lock().unwrap());
        if s.to_transfer == 0 {
            return;
        }
        w.started = (s.done, s.to_transfer);
        w.job.cancelled.store(false, Ordering::Relaxed);
        w.job.paused.store(false, Ordering::Relaxed);
        *w.job.error.lock().unwrap() = None;
        let (job, scratch) = (w.job.clone(), self.data.scratch().join("transfer"));
        self.speed.clear();
        self.phase = Phase::Running;
        self.runner = Some(std::thread::spawn(move || transfer::run(job, source, dest, state, scratch)));
    }

    /// Connects to the current saved server and reads its albums, on another thread.
    fn connect_current(&mut self) {
        self.server = None;
        self.albums.clear();
        let Some(saved) = self.vault.as_ref().and_then(|(_, s)| s.current().cloned()) else {
            self.server_state = ServerState::NoServer;
            self.route_changed();
            return;
        };
        self.server_state = ServerState::Connecting(saved.name.clone());
        let (tx, rx) = channel();
        self.connect_rx = Some(rx);
        std::thread::spawn(move || {
            let r = (|| {
                let s = Server::connect_pinned(&saved.url, saved.trust_self_signed, saved.cert_pin.as_deref())?.with_token(&saved.token);
                s.me().map_err(|_| "The sign-in has ended. Choose Sign In… to sign in again.".to_string())?;
                let albums = s.albums()?;
                Ok((s, albums))
            })();
            let _ = tx.send(r);
        });
        self.route_changed();
    }

    fn sign_out(&mut self, name: &str) {
        let Some((pw, secrets)) = &mut self.vault else { return };
        if let Some(saved) = secrets.servers.iter().find(|s| s.name == name).cloned() {
            // Ends the token on the server when it answers; forgets it either way.
            std::thread::spawn(move || {
                if let Ok(mut s) = Server::connect_pinned(&saved.url, saved.trust_self_signed, saved.cert_pin.as_deref()).map(|s| s.with_token(&saved.token)) {
                    let _ = s.logout();
                }
            });
        }
        secrets.remove_server(name);
        let _ = self.data.save_keeping_google(pw, secrets);
        self.connect_current();
    }

    /// The Sign In sheet: check the address (filling the Name), then log in.
    fn sign_in_check(&mut self, form: &mut SignInForm) {
        if form.url.trim().is_empty() || self.sign_in_rx.is_some() {
            return;
        }
        form.check = Check::Checking;
        form.checked = form.url.trim().to_string();
        let (tx, rx) = channel();
        self.sign_in_rx = Some(rx);
        let (url, trust) = (form.checked.clone(), form.trust);
        std::thread::spawn(move || {
            let r = Server::connect(&url, trust).map(|s| s.version.to_string());
            let _ = tx.send(SignInReply::Checked(url, r));
        });
    }

    fn sign_in_submit(&mut self, form: &mut SignInForm) {
        if self.sign_in_rx.is_some() {
            return;
        }
        form.busy = true;
        form.error = None;
        let (tx, rx) = channel();
        self.sign_in_rx = Some(rx);
        let f = form.clone();
        std::thread::spawn(move || {
            let r = (|| {
                let mut s = Server::connect(&f.url, f.trust)?;
                let token = s.login(f.email.trim(), &f.password).map_err(|e| if e.starts_with("Wrong") { format!("{e} Nothing was saved.") } else { e })?;
                let name = if f.name.trim().is_empty() { host(&f.url) } else { f.name.trim().to_string() };
                Ok(SavedServer { name, url: normalise_url(&f.url), email: f.email.trim().to_string(), token, trust_self_signed: f.trust, cert_pin: s.cert_pin() })
            })();
            let _ = tx.send(SignInReply::LoggedIn(r));
        });
    }

    fn signed_in(&mut self, reply: SignInReply) {
        let Dialog::SignIn(form) = &mut self.dialog else { return };
        match reply {
            SignInReply::Checked(url, r) => {
                if url != form.url.trim() {
                    return;
                }
                form.check = match r {
                    Ok(v) => {
                        if form.name.trim().is_empty() {
                            form.name = host(&url);
                        }
                        Check::Found(v)
                    }
                    Err(e) => Check::Failed(e),
                };
            }
            SignInReply::LoggedIn(Err(e)) => {
                form.busy = false;
                if e.starts_with("The server's certificate") || e.starts_with("No Immich") || e.starts_with("Something answered") {
                    form.check = Check::Failed(e);
                } else {
                    form.error = Some(e);
                }
            }
            SignInReply::LoggedIn(Ok(saved)) => match &mut self.vault {
                Some((pw, secrets)) => {
                    secrets.save_server(saved);
                    let saved = self.data.save_keeping_google(pw, secrets);
                    self.dialog = match saved {
                        Ok(()) => Dialog::None,
                        Err(e) => Dialog::Message("Not saved".into(), e),
                    };
                    self.connect_current();
                }
                None => {
                    let creating = !self.data.has_vault();
                    self.dialog = Dialog::Password { creating, password: String::new(), again: String::new(), error: None, then: Some(saved) };
                }
            },
        }
    }

    /// Cancel on the Choose an Administrator Password sheet: the new sign-in stays for this run only; nothing is saved.
    fn keep_for_this_run(&mut self, saved: SavedServer) {
        let mut secrets = Secrets::default();
        secrets.save_server(saved);
        // An empty password: every later save fails quietly, so nothing reaches the disk.
        self.vault = Some((String::new(), secrets));
        self.connect_current();
    }

    /// The Administrator Password sheet's OK: opens (or creates) the vault and saves a waiting sign-in.
    fn password_entered(&mut self, creating: bool, password: String, again: String, then: Option<SavedServer>) {
        let retry = |error: &str, then: Option<SavedServer>| Dialog::Password { creating, password: String::new(), again: String::new(), error: Some(error.to_string()), then };
        if creating && password.chars().count() < gs_core::store::MIN_PASSWORD {
            self.dialog = retry("Use at least 8 characters.", then);
            return;
        }
        if creating && password != again {
            // The first field is kept; the second is emptied and takes the focus (design/layout.md).
            self.dialog = Dialog::Password { creating, password, again: String::new(), error: Some(DIFFER.into()), then };
            self.focus_second = true;
            return;
        }
        if password.is_empty() {
            self.dialog = retry("The Administrator Password can’t be empty.", then);
            return;
        }
        match self.data.open(&password) {
            Ok(mut secrets) => {
                if let Some(s) = then {
                    secrets.save_server(s);
                    if let Err(e) = self.data.save(&password, &secrets) {
                        self.dialog = Dialog::Message("Not saved".into(), e);
                        return;
                    }
                }
                self.vault = Some((password, secrets));
                self.dialog = Dialog::None;
                self.connect_current();
                // The Google Account sheet asked for the password: back to it, and on with what it was doing.
                if let Some(then) = self.google_after_unlock.take() {
                    self.open_google();
                    match then {
                        GoogleAfterUnlock::Import(client) => self.google_save_client(client),
                        GoogleAfterUnlock::SignIn => self.google_sign_in(),
                    }
                }
            }
            Err(_) => self.dialog = retry(WRONG_PASSWORD, then),
        }
    }

    // ---- Google Account ----

    /// Opens the Google Account sheet with the client and sign-in as they are on disk (the command line may have
    /// changed them), and checks in the background that Google still takes the sign-in.
    fn open_google(&mut self) {
        if let Some((pw, secrets)) = &mut self.vault {
            if let Ok(disk) = self.data.open(pw) {
                secrets.google = disk.google;
                secrets.google_client = disk.google_client;
            }
        }
        self.dialog = Dialog::GoogleAccount(GoogleSheet::default());
        if let (Some(account), None) = (self.google_parts().1, &self.google_wait) {
            let (tx, rx) = channel();
            self.google_check_rx = Some(rx);
            std::thread::spawn(move || {
                let r = gs_core::google::Google::new(account, Endpoints::from_env()).token();
                let _ = tx.send(r.err().filter(|e| gs_core::google::is_ended(e)));
            });
        }
    }

    /// The imported client and the sign-in, as the unlocked vault holds them.
    fn google_parts(&self) -> (Option<GoogleClient>, Option<GoogleAccount>) {
        match &self.vault {
            Some((_, s)) => (s.google_client.clone(), s.google.clone()),
            None => (None, None),
        }
    }

    /// The sign-in address while the sheet waits for the browser.
    pub fn google_link(&self) -> Option<String> {
        self.google_wait.as_ref().map(|w| w.url.clone())
    }

    fn google_sheet(&mut self) -> Option<&mut GoogleSheet> {
        match &mut self.dialog {
            Dialog::GoogleAccount(sheet) => Some(sheet),
            _ => None,
        }
    }

    /// Saves a change to the Google fields: read from disk first, the servers kept as they are there.
    fn google_save(&mut self, change: impl FnOnce(&mut Secrets)) -> Result<(), String> {
        let Some((pw, secrets)) = &mut self.vault else { return Err("The saved sign-ins are locked.".into()) };
        let disk = self.data.save_google(pw, change)?;
        secrets.google = disk.google;
        secrets.google_client = disk.google_client;
        Ok(())
    }

    /// Import Client File… or a file dropped on the sheet: a Desktop client goes into the vault; anything else is
    /// said under the client box and nothing changes.
    fn google_import(&mut self, file: &std::path::Path) {
        let client = std::fs::read_to_string(file).map_err(|e| format!("Can't read {} ({e}).", file.display())).and_then(|t| gs_core::google::read_client(&t));
        match client {
            Err(e) => {
                if let Some(sheet) = self.google_sheet() {
                    sheet.file_error = Some(e);
                }
            }
            Ok(client) if self.vault.is_none() => self.google_unlock_first(GoogleAfterUnlock::Import(client)),
            Ok(client) => self.google_save_client(client),
        }
    }

    fn google_save_client(&mut self, client: GoogleClient) {
        let r = self.google_save(|s| s.set_google_client(client));
        if let Some(sheet) = self.google_sheet() {
            sheet.file_error = r.err();
            sheet.ended = None;
        }
        self.route_changed();
    }

    /// The saved sign-ins are locked (or there are none yet): ask for the Administrator Password, then go on.
    fn google_unlock_first(&mut self, then: GoogleAfterUnlock) {
        self.google_after_unlock = Some(then);
        self.dialog = Dialog::Password { creating: !self.data.has_vault(), password: String::new(), again: String::new(), error: None, then: None };
    }

    /// Sign In with Google…: Google's page in the browser; a thread waits for it to come back.
    fn google_sign_in(&mut self) {
        if self.vault.is_none() {
            self.google_unlock_first(GoogleAfterUnlock::SignIn);
            return;
        }
        let Some(client) = self.google_parts().0 else { return };
        if self.google_wait.is_some() {
            return;
        }
        let endpoints = Endpoints::from_env();
        let sign_in = match SignIn::start(&client.client_id, &endpoints) {
            Ok(s) => s,
            Err(e) => {
                if let Some(sheet) = self.google_sheet() {
                    sheet.ended = Some(e);
                }
                return;
            }
        };
        let url = sign_in.url.clone();
        crate::open_in_browser(&url);
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let stop = cancel.clone();
        std::thread::spawn(move || {
            let _ = tx.send(sign_in.finish_until(&client.client_id, &client.client_secret, &endpoints, Duration::from_secs(600), &stop));
        });
        if let Some(sheet) = self.google_sheet() {
            sheet.ended = None;
        }
        self.google_wait = Some(GoogleWait { url, cancel, rx });
    }

    /// Stops waiting for the browser; nothing is saved.
    fn google_cancel(&mut self) {
        if let Some(w) = self.google_wait.take() {
            w.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Sign Out: forgets the sign-in here and revokes it at Google (in the background; nothing is deleted).
    fn google_sign_out(&mut self) {
        let Some(account) = self.google_parts().1 else { return };
        if self.google_save(|s| s.google = None).is_ok() {
            std::thread::spawn(move || {
                let _ = gs_core::google::revoke(&account.refresh_token, &Endpoints::from_env());
            });
        }
        self.route_changed();
    }

    fn poll_google(&mut self) {
        if let Some(w) = &self.google_wait {
            if let Ok(r) = w.rx.try_recv() {
                self.google_wait = None;
                match r {
                    Ok(account) => {
                        let r = self.google_save(|s| s.google = Some(account));
                        if let Some(sheet) = self.google_sheet() {
                            sheet.ended = r.err();
                        }
                        self.route_changed();
                    }
                    Err(e) if e == gs_core::google::CANCELLED => {}
                    Err(e) => {
                        if let Some(sheet) = self.google_sheet() {
                            sheet.ended = Some(e);
                        }
                    }
                }
            }
        }
        if let Some(rx) = &self.google_check_rx {
            if let Ok(refused) = rx.try_recv() {
                self.google_check_rx = None;
                if let Some(why) = refused {
                    // Google ended the sign-in: forget it, and say so on the sheet.
                    let _ = self.google_save(|s| s.google = None);
                    if let Some(sheet) = self.google_sheet() {
                        sheet.ended = Some(why);
                    }
                    self.route_changed();
                }
            }
        }
    }

    /// Setup Guide: the built-in guide as a web page in the data folder's scratch, opened in the browser.
    fn google_guide(&mut self) {
        match crate::guide::write(&self.data.scratch()) {
            Ok(file) => crate::open_in_browser(&file.display().to_string()),
            Err(e) => {
                if let Some(sheet) = self.google_sheet() {
                    sheet.file_error = Some(e);
                }
            }
        }
    }

    /// The notice line for the route, when it has one.
    fn notice(&self) -> Option<String> {
        // Said whenever Google Photos is the destination, signed in or not (spec 3.5).
        if self.settings.to == DestKind::Google && self.work.as_ref().is_none_or(|w| w.dest.is_none()) {
            return Some("Google Photos can't receive favourites.".into());
        }
        let w = self.work.as_ref()?;
        let dest = w.dest.as_ref()?;
        let assets: Vec<_> = w.job.items.lock().unwrap().iter().map(|i| i.asset.clone()).collect();
        let mut drops = w.source.as_ref().map(|s| s.notes()).unwrap_or_default();
        drops.extend(dest.drops(&assets));
        if drops.is_empty() { None } else { Some(drops.join(" ")) }
    }

    // ---- The parts of the window ----

    fn header(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        ui.horizontal(|ui| {
            self.server_picker(ui, command);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.main_menu(ui, command);
                if pin_button(ui, self.settings.keep_on_top, &keys(ui, &KEEP_ON_TOP)).clicked() {
                    *command = Some(Command::KeepOnTop);
                }
            });
        });
    }

    fn server_picker(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let (name, state, filled) = match &self.server_state {
            ServerState::Locked => ("Saved servers locked".to_string(), String::new(), false),
            ServerState::NoServer => ("Not signed in".to_string(), String::new(), false),
            ServerState::Connecting(n) => (n.clone(), "Connecting…".into(), false),
            ServerState::SignedIn(n) => (n.clone(), "Signed in".into(), true),
            ServerState::Lost(n, _) => (n.clone(), "Not signed in".into(), false),
        };
        let weak = ui.visuals().weak_text_color();
        let strong = ui.visuals().strong_text_color();
        let mut job = egui::text::LayoutJob::default();
        let font = FontId::proportional(13.5);
        job.append(&name, 18.0, egui::TextFormat { font_id: theme::bold(13.5), color: strong, ..Default::default() });
        if !state.is_empty() {
            job.append(&state, 10.0, egui::TextFormat::simple(font.clone(), weak));
        }
        job.append("      ", 0.0, egui::TextFormat::simple(font, weak));
        let button = Button::new(job).right_text("   ").min_size(vec2(250.0, 30.0)).stroke(Stroke::new(1.0, theme::of(ui).separator)).fill(theme::of(ui).content);
        let current = self.vault.as_ref().and_then(|(_, s)| s.current.clone());
        let servers: Vec<String> = self.vault.as_ref().map(|(_, s)| s.servers.iter().map(|s| s.name.clone()).collect()).unwrap_or_default();
        let locked = self.server_state == ServerState::Locked;
        let running = self.running();
        let (menu, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
            ui.set_min_width(230.0);
            if locked {
                item(ui, command, Command::Unlock, true, "Unlock Saved Servers…", "", "Type the Administrator Password to use the servers you saved.");
                ui.separator();
            }
            for s in &servers {
                let on = current.as_deref() == Some(s.as_str());
                let b = Button::new(s.as_str()).selected(on);
                if ui.add_enabled(!running, b).on_hover_text(format!("Use {s}.")).clicked() {
                    *command = Some(Command::UseServer(s.clone()));
                }
            }
            if !servers.is_empty() {
                ui.separator();
            }
            item(ui, command, Command::SignIn, !running, "Sign In…", "", "Add an Immich server: its address, your email and password.");
            let c = current.clone().unwrap_or_default();
            let hover = if c.is_empty() { "Sign out of the server in use and forget it.".to_string() } else { format!("Sign out of {c} and forget it.") };
            item(ui, command, Command::SignOut(c.clone()), !running && !c.is_empty(), "Sign Out", "", &hover);
        });
        let r = menu.rect;
        let dot = pos2(r.left() + 18.0, r.center().y);
        let colour = ui.visuals().strong_text_color();
        if filled {
            ui.painter().circle_filled(dot, 4.5, colour);
        } else {
            ui.painter().circle_stroke(dot, 4.5, Stroke::new(1.3, colour));
        }
        chevron(ui, pos2(r.right() - 18.0, r.center().y), weak);
        let hover = match &self.server_state {
            ServerState::Lost(_, why) => format!("Which Immich server to use, and whether you’re signed in. {why}"),
            _ => "Which Immich server to use, and whether you’re signed in. Choose Sign In… to add one.".into(),
        };
        let label = format!("Server: {name} {state}");
        menu.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.trim()));
        menu.on_hover_text(hover);
    }

    /// The ☰ Main Menu: every command of the app.
    fn main_menu(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let key = keys;
        let running = self.running();
        let paused = self.work.as_ref().is_some_and(|w| w.job.paused.load(Ordering::Relaxed));
        let can_start = self.can_start();
        let failed = self.summary_now().is_some_and(|s| s.failed > 0);
        let has_list = self.work.is_some();
        let (menu, _) = egui::containers::menu::MenuButton::from_button(Button::new("     ").min_size(vec2(34.0, 30.0))).ui(ui, |ui| {
            ui.set_min_width(240.0);
            item(ui, command, Command::Servers, true, "Servers…", "", "Your saved Immich servers: use one, sign in to another, or sign out.");
            item(ui, command, Command::GoogleAccount, true, "Google Account…", "", "Your own Google Cloud client and the Google sign-in, for Google Photos, Google Drive and Takeout in Drive.");
            item(ui, command, Command::Settings, true, "Settings…", &key(ui, &SETTINGS), "Light or dark, and where the app keeps its data.");
            ui.separator();
            ui.menu_button("Transfer", |ui| {
                ui.set_min_width(210.0);
                item(ui, command, Command::Start, can_start, "Start", &key(ui, &START), "Transfer the ticked files.");
                let (word, hover) = if paused { ("Resume", "Carry on.") } else { ("Pause", "Let the files in progress finish, then wait.") };
                item(ui, command, Command::PauseResume, running, word, &key(ui, &PAUSE), hover);
                item(ui, command, Command::Cancel, running, "Cancel", &key(ui, &CANCEL), "Stop after the files in progress; nothing half-made is left on the server.");
                item(ui, command, Command::Clear, self.can_clear(), "Clear", &key(ui, &CLEAR), CLEAR_HOVER);
                ui.separator();
                item(ui, command, Command::RetryFailed, failed && !running, "Retry Failed", &key(ui, &RETRY), "Put every failed file back in the queue.");
            });
            ui.menu_button("Edit", |ui| {
                ui.set_min_width(210.0);
                item(ui, command, Command::Find, true, "Find", &key(ui, &FIND), "Show only files whose name contains this text.");
                item(ui, command, Command::SelectAll, has_list && !running, "Select All", &key(ui, &SELECT_ALL), "Tick every file in the list.");
                item(ui, command, Command::DeselectAll, has_list && !running, "Deselect All", &key(ui, &DESELECT_ALL), "Untick every file; unticked files are not transferred.");
            });
            ui.menu_button("View", |ui| {
                ui.set_min_width(210.0);
                let b = Button::new("Keep on Top").selected(self.settings.keep_on_top).shortcut_text(key(ui, &KEEP_ON_TOP));
                if ui.add(b).on_hover_text("Keep this window above other windows.").clicked() {
                    *command = Some(Command::KeepOnTop);
                }
                ui.separator();
                for (c, k) in SortColumn::ALL.into_iter().zip(SORT_KEYS) {
                    let on = self.settings.sort.is_some_and(|s| s.column == c);
                    // On the marked item the shortcut takes the label's colour, readable on the selection fill.
                    let mut shortcut = RichText::new(key(ui, &k));
                    if on {
                        shortcut = shortcut.color(ui.visuals().selection.stroke.color);
                    }
                    let b = Button::new(format!("Sort by {}", c.label())).selected(on).shortcut_text(shortcut);
                    if ui.add(b).on_hover_text(sort_hover(c)).clicked() {
                        *command = Some(Command::SortBy(c));
                        ui.close();
                    }
                }
            });
            ui.separator();
            item(ui, command, Command::BackUp, true, "Back Up App Data…", "", "Save the saved servers (still locked) and the record of past transfers to one file.");
            item(ui, command, Command::Restore, !running, "Restore App Data…", "", "Put back the app’s data from a backup file, after asking.");
            ui.separator();
            item(ui, command, Command::Help, true, &format!("{APP_NAME} Help"), &key(ui, &HELP), "How to move photos and videos with this app.");
            item(ui, command, Command::About, true, &format!("About {APP_NAME}"), "", "Version and author.");
            ui.separator();
            #[cfg(not(windows))]
            let quit_key = key(ui, &QUIT);
            #[cfg(windows)]
            let quit_key = String::new();
            let quit_hover = if running { "Close the app. The transfer stops; files already sent stay sent, and the rest wait for the next Start." } else { "Close the app." };
            item(ui, command, Command::Quit, true, QUIT_LABEL, &quit_key, quit_hover);
        });
        let bars = menu.rect.center();
        let stroke = Stroke::new(1.5, ui.visuals().widgets.inactive.fg_stroke.color);
        for dy in [-4.5, 0.0, 4.5] {
            ui.painter().hline(bars.x - 7.0..=bars.x + 7.0, bars.y + dy, stroke);
        }
        menu.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Main Menu"));
        menu.on_hover_text("Main menu: servers, settings, transfer commands, back up and restore.");
    }

    fn route_row(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let running = self.running();
        let key = keys;
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().interact_size.y = 30.0;
            ui.add_space(0.0);
            ui.label(RichText::new("From").color(ui.visuals().weak_text_color()));
            let mut from = self.settings.from;
            ui.add_enabled_ui(!running, |ui| {
                theme::field_look(ui);
                let r = egui::ComboBox::from_id_salt("from").width(130.0).icon(combo_chevron).selected_text(from.label()).show_ui(ui, |ui| {
                    for &k in SourceKind::ALL {
                        ui.selectable_value(&mut from, k, k.label());
                    }
                });
                r.response.on_hover_text("Where the photos and videos come from.");
            });
            if from != self.settings.from {
                self.settings.from = from;
                self.route_changed();
            }
            match self.settings.from {
                SourceKind::Folder => {
                    let shown = match self.settings.from_items.as_slice() {
                        [] => self.settings.from_folder.as_ref().map(|p| (tilde(p), p.display().to_string())),
                        [one] => Some((tilde(one), one.display().to_string())),
                        many => Some((format!("{} items", many.len()), many.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))),
                    };
                    path_field(ui, shown, "No folder chosen", 170.0, self.dialog == Dialog::None);
                    let b = ui.add_enabled(!running, Button::new("Choose…"));
                    if b.on_hover_text(format!("Choose the folder to read. You can also drop files or folders on the window. ({})", key(ui, &OPEN))).clicked() {
                        *command = Some(Command::ChooseSource);
                    }
                }
                SourceKind::Immich => self.album_picker(ui, running),
                SourceKind::Photos if cfg!(windows) => {
                    ui.label(RichText::new("iCloud for Windows folder").color(theme::of(ui).secondary))
                        .on_hover_text("The Photos folder of iCloud for Windows (Pictures\\iCloud Photos\\Photos), which it keeps in step with iCloud Photos.");
                }
                SourceKind::Photos => {
                    ui.label(RichText::new("Photos library on this Mac").color(theme::of(ui).secondary))
                        .on_hover_text("The Photos library, which Photos keeps in step with iCloud Photos. macOS asks once for access.");
                }
                SourceKind::AppleExport => {
                    let parts = &self.settings.apple_export;
                    let text = match parts.as_slice() {
                        [] => "No export chosen".to_string(),
                        [one] => one.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                        _ => format!("{} parts", parts.len()),
                    };
                    let all = parts.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
                    let colour = if parts.is_empty() { theme::of(ui).secondary } else { ui.visuals().text_color() };
                    ui.label(RichText::new(&text).color(colour)).on_hover_text(if all.is_empty() {
                        "Apple's copy of your iCloud Photos, from privacy.apple.com (Request a copy of your data). Choose its .zip parts, or drop them or the unpacked folder on the window.".to_string()
                    } else {
                        all
                    });
                    let b = ui.add_enabled(!running, Button::new("Choose…"));
                    if b.on_hover_text(format!("Choose the .zip parts of Apple's export. You can also drop them, or the unpacked folder, on the window. ({})", key(ui, &OPEN))).clicked() {
                        *command = Some(Command::ChooseSource);
                    }
                }
                SourceKind::Takeout => {
                    ui.add_enabled_ui(!running, |ui| {
                        theme::field_look(ui);
                        let r = egui::ComboBox::from_id_salt("takeout-from").width(150.0).icon(combo_chevron).selected_text("Files on this computer").show_ui(ui, |ui| {
                            let _ = ui.selectable_label(true, "Files on this computer");
                            ui.add_enabled(false, egui::Button::selectable(false, "Google Drive")).on_disabled_hover_text("Reading the archives from Google Drive comes with the Google account.");
                        });
                        r.response.on_hover_text("Read the Takeout archives from Google Drive, or from files on this computer.");
                    });
                    let n = self.settings.takeout.len();
                    let text = match self.settings.takeout.as_slice() {
                        [] => "No archives chosen".to_string(),
                        [one] if one.is_dir() => one.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                        _ => format!("{n} archive{}", if n == 1 { "" } else { "s" }),
                    };
                    let all = self.settings.takeout.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
                    let colour = if n == 0 { theme::of(ui).secondary } else { ui.visuals().text_color() };
                    ui.label(RichText::new(&text).color(colour)).on_hover_text(if all.is_empty() { "Choose the archives, or drop them or the unpacked folder on the window.".to_string() } else { all });
                    let b = ui.add_enabled(!running, Button::new("Choose…"));
                    if b.on_hover_text(format!("{} ({})", if cfg!(target_os = "macos") { "Choose the Takeout archives (.zip or .tgz) or an unpacked Takeout folder. You can also drop them on the window." } else { "Choose the Takeout archives (.zip or .tgz). You can also drop them, or an unpacked Takeout folder, on the window." }, key(ui, &OPEN))).clicked() {
                        *command = Some(Command::ChooseSource);
                    }
                }
            }
            ui.add_space(4.0);
            let arrow = ui.allocate_exact_size(vec2(26.0, 20.0), Sense::hover()).0;
            let c = arrow.center();
            let colour = ui.visuals().text_color();
            ui.painter().line_segment([c - vec2(11.0, 0.0), c + vec2(11.0, 0.0)], Stroke::new(1.3, colour));
            ui.painter().line_segment([c + vec2(11.0, 0.0), c + vec2(6.0, -4.5)], Stroke::new(1.3, colour));
            ui.painter().line_segment([c + vec2(11.0, 0.0), c + vec2(6.0, 4.5)], Stroke::new(1.3, colour));
            ui.add_space(4.0);
            ui.label(RichText::new("To").color(ui.visuals().weak_text_color()));
            let mut to = self.settings.to;
            ui.add_enabled_ui(!running, |ui| {
                theme::field_look(ui);
                let r = egui::ComboBox::from_id_salt("to").width(130.0).icon(combo_chevron).selected_text(to.label()).show_ui(ui, |ui| {
                    for &k in DestKind::ALL {
                        ui.selectable_value(&mut to, k, k.label());
                    }
                });
                r.response.on_hover_text("Where they go. For Immich, the server chosen at the top.");
            });
            if to != self.settings.to {
                self.settings.to = to;
                self.route_changed();
            }
            if self.settings.to == DestKind::Photos && cfg!(windows) {
                ui.label(RichText::new("iCloud for Windows folder").color(theme::of(ui).secondary))
                    .on_hover_text("Files go into the Photos folder of iCloud for Windows, which uploads them to iCloud Photos. Only what is inside each file goes with it: albums and favourites need the Mac.");
            } else if self.settings.to == DestKind::Photos {
                ui.label(RichText::new("Albums named as at the source").color(theme::of(ui).secondary))
                    .on_hover_text("Each album at the source becomes a Photos album of the same name; missing ones are made.");
            } else if self.settings.to == DestKind::Google {
                self.google_album_picker(ui, running);
            } else if self.settings.to == DestKind::Drive {
                ui.label(RichText::new("Syncher folder, a folder per album").color(theme::of(ui).secondary))
                    .on_hover_text("Files go into the folder Syncher at the top of your Google Drive, each in a folder named after its first album; files in no album go into Syncher itself.");
            }
            if self.settings.to == DestKind::Folder {
                path_field(ui, self.settings.to_folder.as_ref().map(|p| (tilde(p), p.display().to_string())), "No folder chosen", 150.0, self.dialog == Dialog::None);
                let b = ui.add_enabled(!running, Button::new("Choose…"));
                if b.on_hover_text(format!("Choose the folder to save into. ({})", key(ui, &OPEN_DEST))).clicked() {
                    *command = Some(Command::ChooseDestination);
                }
            }
        });
    }

    /// To Google Photos: albums named as at the source (default), or one album for everything.
    fn google_album_picker(&mut self, ui: &mut egui::Ui, running: bool) {
        const NAMED: &str = "Albums named as at the source";
        let mut album = self.settings.google_album.clone().unwrap_or_default();
        let before = album.clone();
        ui.add_enabled_ui(!running, |ui| {
            theme::field_look(ui);
            let shown = if album.trim().is_empty() { NAMED.to_string() } else { album.clone() };
            let r = egui::ComboBox::from_id_salt("google_album").width(ui.available_width() - 2.0).icon(combo_chevron).selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(album.trim().is_empty(), NAMED).on_hover_text("Each album at the source becomes a Google Photos album of the same name, made by this app.").clicked() {
                    album.clear();
                }
                ui.separator();
                ui.label(RichText::new("Or one album for everything:").color(theme::of(ui).secondary));
                ui.add(egui::TextEdit::singleline(&mut album).hint_text("Album name").desired_width(200.0));
            });
            r.response.on_hover_text("Which Google Photos albums the files go into (albums this app makes).");
        });
        if album != before {
            self.settings.google_album = Some(album.trim().to_string()).filter(|a| !a.is_empty());
            self.route_changed();
        }
    }

    fn album_picker(&mut self, ui: &mut egui::Ui, running: bool) {
        let text = match self.chosen_albums.as_slice() {
            [] => "All albums".to_string(),
            [one] => one.clone(),
            many => format!("{} albums", many.len()),
        };
        let mut changed = false;
        ui.add_enabled_ui(!running && self.server.is_some(), |ui| {
            theme::field_look(ui);
            let r = egui::ComboBox::from_id_salt("albums").width(220.0).icon(combo_chevron).selected_text(text).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
                let mut all = self.chosen_albums.is_empty();
                if ui.checkbox(&mut all, "All albums").on_hover_text("Copy everything on the server.").changed() && all {
                    self.chosen_albums.clear();
                    changed = true;
                }
                ui.separator();
                for a in &self.albums {
                    let mut on = self.chosen_albums.contains(&a.name);
                    if ui.checkbox(&mut on, &a.name).on_hover_text(format!("{} photos and videos", a.count)).changed() {
                        if on {
                            self.chosen_albums.push(a.name.clone());
                        } else {
                            self.chosen_albums.retain(|n| n != &a.name);
                        }
                        changed = true;
                    }
                }
            });
            r.response.on_hover_text("Which albums to copy: all of them, or the ones you tick.");
        });
        if changed {
            self.route_changed();
        }
    }

    fn summary(&self, ui: &mut egui::Ui) {
        // Nothing counted yet while the source is still being read.
        let s = self.summary_now().filter(|s| self.phase != Phase::Reading || s.photos + s.videos > 0);
        let figures: [(&str, Option<String>, &str); 5] = [
            ("Photos", s.as_ref().map(|s| count(s.photos)), "Photos found at the source."),
            ("Videos", s.as_ref().map(|s| count(s.videos)), "Videos found at the source."),
            ("Total size", s.as_ref().map(|s| size(s.bytes)), "The size of everything found at the source."),
            ("Already there", s.as_ref().filter(|_| self.phase != Phase::Reading).map(|s| count(s.already_there)), "Files the destination already has; they are skipped."),
            ("To transfer", s.as_ref().filter(|_| self.phase != Phase::Reading).map(|s| count(s.to_transfer)), "Ticked files the destination doesn’t have yet."),
        ];
        let gap = 10.0;
        let width = ((ui.available_width() - gap * 4.0) / 5.0).floor();
        let palette = theme::of(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, hover) in figures {
                let (rect, response) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
                ui.painter().rect(rect, 6.0, palette.card, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
                ui.painter().text(rect.left_top() + vec2(12.0, 9.0), Align2::LEFT_TOP, label, FontId::proportional(12.0), palette.secondary);
                let v = value.clone().unwrap_or_else(|| "—".into());
                ui.painter().text(rect.left_top() + vec2(12.0, 26.0), Align2::LEFT_TOP, &v, FontId::proportional(19.0), ui.visuals().strong_text_color());
                let text = format!("{label}: {v}");
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
                // egui stops clicks behind a sheet but not the hover text of hover-only items.
                if self.dialog == Dialog::None {
                    response.on_hover_text(hover);
                }
            }
        });
    }

    fn list_bar(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let counts = self.work.as_ref().map(|w| w.job.counts()).unwrap_or([0; 5]);
        let total: usize = counts.iter().sum();
        let running = self.running();
        let failed = counts[4] > 0;
        let has = total > 0;
        let palette = theme::of(ui);
        let key = keys;
        ui.horizontal(|ui| {
            // The state filter: segments sized to their labels, the chosen one raised.
            let frame = egui::Frame::new().fill(palette.card).stroke(Stroke::new(1.0, palette.separator)).corner_radius(7.0).inner_margin(2.0);
            frame.show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (i, f) in Filter::ALL.into_iter().enumerate() {
                    let n = if i == 0 { total } else { counts[i - 1] };
                    let text = format!("{} {}", f.label(), count(n));
                    let on = self.filter == f;
                    let galley = ui.painter().layout_no_wrap(text.clone(), theme::bold(13.0), ui.visuals().text_color());
                    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 22.0, 24.0), Sense::click());
                    if on {
                        ui.painter().rect(rect, 5.0, palette.content, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, 5.0, palette.capsule);
                    } else if i > 0 && self.filter != Filter::ALL[i - 1] {
                        // A thin divider between two segments that aren't chosen.
                        ui.painter().vline(rect.left(), rect.y_range().shrink(6.0), Stroke::new(1.0, palette.separator));
                    }
                    let font = if on { theme::bold(13.0) } else { FontId::proportional(13.0) };
                    let colour = if on { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, &text, font, colour);
                    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, &text));
                    if response.on_hover_text("Show only files in this state.").clicked() {
                        self.filter = f;
                    }
                }
            });
            ui.add_space(4.0);
            let find = ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Find").desired_width(150.0).margin(egui::Margin { left: 26, right: 6, top: 4, bottom: 4 }));
            // The magnifier, drawn so it needs no font.
            let m = pos2(find.rect.left() + 13.0, find.rect.center().y - 1.0);
            let s = Stroke::new(1.4, palette.secondary);
            ui.painter().circle_stroke(m, 4.5, s);
            ui.painter().line_segment([m + vec2(3.3, 3.3), m + vec2(7.0, 7.0)], s);
            find.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SearchInput, true, "Find"));
            if std::mem::take(&mut self.focus_find) {
                find.request_focus();
            }
            find.on_hover_text(format!("Show only files whose name contains this text. ({})", key(ui, &FIND)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(failed && !running, Button::new("Retry Failed")).on_hover_text(format!("Put every failed file back in the queue. ({})", key(ui, &RETRY))).on_disabled_hover_text("Put every failed file back in the queue.").clicked() {
                    *command = Some(Command::RetryFailed);
                }
                if ui.add_enabled(has && !running, Button::new("Deselect All")).on_hover_text(format!("Untick every file; unticked files are not transferred. ({})", key(ui, &DESELECT_ALL))).clicked() {
                    *command = Some(Command::DeselectAll);
                }
                if ui.add_enabled(has && !running, Button::new("Select All")).on_hover_text(format!("Tick every file in the list. ({})", key(ui, &SELECT_ALL))).clicked() {
                    *command = Some(Command::SelectAll);
                }
            });
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let palette = theme::of(ui);
        let outer = ui.available_rect_before_wrap();
        ui.painter().rect(outer, 6.0, palette.content, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
        let state_width = (outer.width() * 0.33).clamp(240.0, 420.0);
        let date_width = 150.0;
        let size_width = 90.0;
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(outer.shrink(1.0)));
        let ui = &mut child;
        // Heading.
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let weak = palette.secondary;
        let font = theme::bold(12.5);
        let name_x = head.left() + 62.0;
        let date_x = head.right() - date_width;
        let state_x = date_x - state_width;
        let size_right = state_x - 24.0;
        // Each heading sorts by its column; the sorted one is darker, with a triangle pointing the way it runs.
        for (column, x, align) in [(SortColumn::Name, name_x, Align2::LEFT_CENTER), (SortColumn::Size, size_right, Align2::RIGHT_CENTER), (SortColumn::State, state_x, Align2::LEFT_CENTER), (SortColumn::Date, date_x, Align2::LEFT_CENTER)] {
            let sorted = self.settings.sort.filter(|s| s.column == column);
            let colour = if sorted.is_some() { ui.visuals().strong_text_color() } else { weak };
            let galley = ui.painter().layout_no_wrap(column.label().into(), font.clone(), colour);
            let text_rect = align.anchor_size(pos2(x, head.center().y), galley.size());
            let hit = text_rect.expand2(vec2(6.0, 4.0)).union(egui::Rect::from_min_size(text_rect.right_top(), vec2(18.0, text_rect.height())));
            let response = ui.interact(hit, ui.scope_id().with(("sort", column.label())), Sense::click());
            if response.hovered() && self.dialog == Dialog::None {
                ui.painter().rect_filled(hit, 4.0, palette.hover);
            }
            ui.painter().galley(text_rect.min, galley, colour);
            if let Some(s) = sorted {
                let c = pos2(text_rect.right() + 9.0, head.center().y);
                let (tip, base) = if s.descending { (3.0, -2.5) } else { (-3.0, 2.5) };
                let points = vec![pos2(c.x - 4.0, c.y + base), pos2(c.x + 4.0, c.y + base), pos2(c.x, c.y + tip)];
                ui.painter().add(egui::Shape::convex_polygon(points, colour, Stroke::NONE));
            }
            let label = format!("Sort by {}", column.label());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, sorted.is_some(), &label));
            let hover = format!("{} ({})", sort_hover(column), keys(ui, &SORT_KEYS[column as usize]));
            if response.on_hover_text(hover).clicked() {
                *command = Some(Command::SortBy(column));
            }
        }
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, palette.separator));
        let _ = size_width;

        let Some(work) = &self.work else {
            self.empty(ui, command, None);
            return;
        };
        let job = work.job.clone();
        let find = self.find.to_lowercase();
        let by_name = self.settings.from == SourceKind::Folder;
        let rows: Vec<usize> = {
            let items = job.items.lock().unwrap();
            let mut rows: Vec<usize> = items
                .iter()
                .enumerate()
                .filter(|(_, i)| self.filter.keeps(&i.status) && (find.is_empty() || i.asset.relative.to_lowercase().contains(&find)))
                .map(|(n, _)| n)
                .collect();
            if let Some(sort) = self.settings.sort {
                sort_rows(&mut rows, &items, sort, by_name);
            }
            rows
        };
        if rows.is_empty() {
            let why = match &self.phase {
                Phase::Reading => Some("Reading the source…".to_string()),
                _ if job.items.lock().unwrap().is_empty() => Some("No photos or videos were found here.".to_string()),
                _ => Some("No files match.".to_string()),
            };
            self.empty(ui, command, why);
            return;
        }
        let running = self.running();
        let row_h = 30.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, rows.len(), |ui, range| {
            for &n in &rows[range] {
                let item = job.items.lock().unwrap()[n].clone();
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, palette.hover);
                }
                ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, palette.separator));
                let cy = rect.center().y;
                // Tick box.
                let box_rect = egui::Rect::from_center_size(pos2(rect.left() + 22.0, cy), vec2(18.0, 18.0));
                let tick = ui.interact(box_rect, ui.scope_id().with(("tick", n)), Sense::click());
                // Drawn dark even while running, as in the mockup; changes wait until the transfer ends.
                tick_box(ui, box_rect, item.selected, true);
                tick.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !running, item.selected, format!("Transfer {}", item.asset.filename)));
                if tick.on_hover_text("Transfer this file.").clicked() && !running {
                    let mut items = job.items.lock().unwrap();
                    items[n].selected = !items[n].selected;
                }
                state_icon(ui, pos2(rect.left() + 46.0, cy), &item.status);
                let text = ui.visuals().text_color();
                let name_font = FontId::proportional(13.5);
                let max_name = (size_right - 70.0 - name_x).max(40.0);
                // A folder's rows show the name (the path is in the hover text); other sources' rows show the
                // album or Takeout folder too, as in their mockups.
                let shown = if by_name { &item.asset.filename } else { &item.asset.relative };
                let name = ui.painter().layout(shown.clone(), name_font.clone(), text, max_name);
                let name_galley = elide(ui, shown, name_font, text, max_name, name);
                ui.painter().galley(pos2(name_x, cy - name_galley.size().y / 2.0), name_galley, text);
                ui.painter().text(pos2(size_right, cy), Align2::RIGHT_CENTER, size(item.asset.size), FontId::proportional(13.5), palette.secondary);
                match &item.status {
                    Status::Active(what, f) if what != "Hashing" && *f > 0.0 => {
                        let bar = egui::Rect::from_min_size(pos2(state_x, cy - 3.0), vec2((state_width - 80.0).max(60.0), 6.0));
                        ui.painter().rect_filled(bar, 3.0, palette.capsule);
                        let mut done = bar;
                        done.set_width(bar.width() * f.clamp(0.0, 1.0));
                        ui.painter().rect_filled(done, 3.0, palette.secondary);
                        ui.painter().text(pos2(bar.right() + 40.0, cy), Align2::RIGHT_CENTER, format!("{} %", (f * 100.0).round() as u32), FontId::proportional(13.0), text);
                    }
                    s => {
                        let (words, colour) = state_words(s, text, palette.secondary);
                        let g = ui.painter().layout(words.clone(), FontId::proportional(13.5), colour, state_width - 16.0);
                        let g = elide(ui, &words, FontId::proportional(13.5), colour, state_width - 16.0, g);
                        ui.painter().galley(pos2(state_x, cy - g.size().y / 2.0), g, colour);
                    }
                }
                let date = shown_date(&item.asset);
                ui.painter().text(pos2(date_x, cy), Align2::LEFT_CENTER, &date, FontId::proportional(13.5), palette.secondary);
                let label = format!("{}, {}, {}, {}", item.asset.filename, size(item.asset.size), state_words(&item.status, text, text).0, date);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
                // egui stops clicks behind a sheet but not the hover text of hover-only items.
                if self.dialog == Dialog::None {
                    let (thumbs, server) = (&mut self.thumbs, self.server.as_ref());
                    response.on_hover_ui(|ui| {
                        // A small picture of the file at the left, the text beside it, both at the top; the text
                        // keeps the width it had without the picture.
                        ui.set_max_width(ui.spacing().tooltip_width + 164.0);
                        ui.horizontal_top(|ui| {
                            let preview = thumbs.get(ui.ctx(), &item.asset, server);
                            preview_tile(ui, &item.asset, &preview);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                let mut head = match &item.asset.origin {
                                    gs_core::asset::Origin::File(p) => tilde(p),
                                    _ => item.asset.relative.clone(),
                                };
                                if let Some(t) = item.asset.taken {
                                    head.push_str(&format!(" · taken {}", t.format("%-d %b %Y")));
                                }
                                ui.label(RichText::new(head).font(theme::bold(13.5)));
                                ui.label(format!("{}{}", size(item.asset.size), if item.asset.albums.is_empty() { String::new() } else { format!(" · albums: {}", item.asset.albums.join(", ")) }));
                                if let Status::Failed(why) = &item.status {
                                    ui.label(why);
                                }
                            });
                        });
                    });
                }
            }
        });
    }

    /// The empty list: "Choose a source, or drop files or folders here", or why there is nothing to show.
    fn empty(&self, ui: &mut egui::Ui, command: &mut Option<Command>, why: Option<String>) {
        let area = ui.available_rect_before_wrap();
        let palette = theme::of(ui);
        let box_rect = egui::Rect::from_center_size(area.center(), vec2(380.0, 128.0).min(area.size() - vec2(20.0, 20.0)));
        let reason = why.or_else(|| match &self.phase {
            // The footer says how to sign in; the list says only what is missing, on one line.
            Phase::Idle(Some(e)) if e == GOOGLE_SIGN_IN => Some("Not signed in to Google".into()),
            Phase::Idle(Some(e)) => Some(e.clone()),
            _ => None,
        });
        let corners = [box_rect.left_top(), box_rect.right_top(), box_rect.right_bottom(), box_rect.left_bottom(), box_rect.left_top()];
        ui.painter().extend(egui::Shape::dashed_line(&corners, Stroke::new(1.2, palette.secondary), 6.0, 5.0));
        let c = box_rect.center();
        let stroke = Stroke::new(1.5, palette.secondary);
        ui.painter().line_segment([c + vec2(0.0, -48.0), c + vec2(0.0, -26.0)], stroke);
        ui.painter().line_segment([c + vec2(0.0, -26.0), c + vec2(-7.0, -33.0)], stroke);
        ui.painter().line_segment([c + vec2(0.0, -26.0), c + vec2(7.0, -33.0)], stroke);
        ui.painter().line_segment([c + vec2(-12.0, -22.0), c + vec2(12.0, -22.0)], stroke);
        let text = reason.unwrap_or_else(|| "Choose a source, or drop files or folders here".into());
        let mut job = egui::text::LayoutJob::simple(text.clone(), FontId::proportional(14.0), palette.secondary, box_rect.width() - 30.0);
        job.halign = Align::Center;
        let g = ui.painter().layout_job(job);
        // A centred galley is drawn around its x; keep the reason's lines and the button below evenly apart.
        let at = egui::Rect::from_min_size(pos2(c.x - g.size().x / 2.0, c.y - 4.0), g.size());
        let below = at.bottom();
        ui.painter().galley(pos2(c.x, at.min.y), g, palette.secondary);
        let r = ui.interact(at, ui.scope_id().with("empty"), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
        if matches!(self.settings.from, SourceKind::Folder | SourceKind::Takeout | SourceKind::AppleExport) && !self.running() && self.phase != Phase::Reading {
            let b = ui.put(egui::Rect::from_center_size(pos2(c.x, (c.y + 38.0).max(below + 25.0)), vec2(90.0, 26.0)), Button::new("Choose…"));
            if b.on_hover_text("Choose the folder to read. You can also drop files or folders on the window.").clicked() {
                *command = Some(Command::ChooseSource);
            }
        }
    }

    /// The source's own account of its reading (the Takeout archives), while a scan reads it.
    fn reading_progress(&self) -> Option<(String, String, f32)> {
        let w = self.work.as_ref()?;
        let source = w.reading.lock().unwrap().clone()?;
        source.progress()
    }

    /// Clear has something to do: a list, or a source chosen, and no transfer running.
    fn can_clear(&self) -> bool {
        let s = &self.settings;
        !self.running() && (self.work.is_some() || s.from_folder.is_some() || !s.from_items.is_empty() || !s.takeout.is_empty() || !s.apple_export.is_empty())
    }

    fn can_start(&self) -> bool {
        matches!(self.phase, Phase::Ready | Phase::Finished(_)) && self.summary_now().is_some_and(|s| s.to_transfer > 0)
    }

    /// Bytes a second over the last few seconds.
    fn speed(&self) -> Option<f64> {
        let (a, b) = (self.speed.front()?, self.speed.back()?);
        let secs = b.0.duration_since(a.0).as_secs_f64();
        (secs >= 1.0 && b.1 > a.1).then(|| (b.1 - a.1) as f64 / secs)
    }

    fn footer(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let palette = theme::of(ui);
        let summary = self.summary_now();
        let paused = self.work.as_ref().is_some_and(|w| w.job.paused.load(Ordering::Relaxed));
        let (done_now, to_go) = match (&self.work, &summary) {
            (Some(w), Some(s)) if matches!(self.phase, Phase::Running | Phase::Finished(_)) => (s.done.saturating_sub(w.started.0), w.started.1),
            _ => (0, summary.as_ref().map(|s| s.to_transfer).unwrap_or(0)),
        };
        let reading = if self.phase == Phase::Reading { self.reading_progress() } else { None };
        let fraction = match &reading {
            Some((_, _, f)) => *f,
            None if to_go == 0 => 0.0,
            None => done_now as f32 / to_go as f32,
        };
        let mut error = false;
        let words = match &self.phase {
            Phase::Idle(None) => "Nothing to transfer yet".to_string(),
            // A hint (sign in, choose a folder), or the state file that can't be read.
            Phase::Idle(Some(e)) => {
                error = self.state.is_none();
                e.clone()
            }
            Phase::Reading if self.reading_progress().is_some() => self.reading_progress().map(|p| p.0).unwrap_or_default(),
            Phase::Reading => {
                let c = self.work.as_ref().map(|w| w.job.counts()).unwrap_or([0; 5]);
                let n: usize = c.iter().sum();
                if c[1] > 0 { format!("Checking {} files…", count(n)) } else { "Reading the source…".to_string() }
            }
            Phase::Ready if to_go == 0 => "Nothing to transfer: the destination has everything".to_string(),
            Phase::Ready => format!("Ready · {} to transfer", count(to_go)),
            Phase::Running if paused => format!("Paused · {} of {}", count(done_now), count(to_go)),
            Phase::Running => format!("{} of {}", count(done_now), count(to_go)),
            Phase::Finished(Some(e)) => {
                error = true;
                format!("Stopped: {e}")
            }
            Phase::Finished(None) => {
                let f = summary.as_ref().map(|s| s.failed).unwrap_or(0);
                if f > 0 { format!("Finished · {} of {} done, {} failed", count(done_now), count(to_go), count(f)) } else { format!("Finished · {} of {} done", count(done_now), count(to_go)) }
            }
        };
        let speed_text = match (self.running(), self.speed()) {
            (true, Some(bps)) if !paused => {
                let left = self.work.as_ref().map(|w| w.job.items.lock().unwrap().iter().filter(|i| i.selected && matches!(i.status, Status::Waiting | Status::Active(..))).map(|i| i.asset.size).sum::<u64>()).unwrap_or(0);
                format!("{}/s · {}", size(bps as u64), time_left(left as f64 / bps))
            }
            _ => reading.map(|r| r.1).unwrap_or_default(),
        };
        ui.horizontal(|ui| {
            let left_width = (ui.available_width() * 0.55).max(300.0);
            ui.vertical(|ui| {
                ui.set_width(left_width);
                let (bar, _) = ui.allocate_exact_size(vec2(left_width, 6.0), Sense::hover());
                ui.painter().rect_filled(bar, 3.0, palette.capsule);
                let mut part = bar;
                part.set_width(bar.width() * fraction.clamp(0.0, 1.0));
                ui.painter().rect_filled(part, 3.0, palette.secondary);
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let colour = if error { palette.danger } else { ui.visuals().strong_text_color() };
                    ui.add(egui::Label::new(RichText::new(&words).color(colour)).truncate()).on_hover_text(&words);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&speed_text).color(palette.secondary));
                    });
                });
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let key = keys;
                // Right to left, so they read Start · Pause · Clear · Cancel.
                let running = self.running();
                let hover = "Stop after the files in progress; nothing half-made is left on the server.";
                if ui.add_enabled(running, Button::new("Cancel").min_size(vec2(84.0, 28.0))).on_hover_text(format!("{hover} ({})", key(ui, &CANCEL))).on_disabled_hover_text(hover).clicked() {
                    *command = Some(Command::Cancel);
                }
                let can_clear = self.can_clear() && self.dialog == Dialog::None;
                if ui.add_enabled(can_clear, Button::new("Clear").min_size(vec2(84.0, 28.0))).on_hover_text(format!("{CLEAR_HOVER} ({})", key(ui, &CLEAR))).on_disabled_hover_text(CLEAR_HOVER).clicked() {
                    *command = Some(Command::Clear);
                }
                let (word, hover) = if paused { ("Resume", "Carry on.") } else { ("Pause", "Let the files in progress finish, then wait.") };
                if ui.add_enabled(running, Button::new(word).min_size(vec2(84.0, 28.0))).on_hover_text(format!("{hover} ({})", key(ui, &PAUSE))).on_disabled_hover_text(hover).clicked() {
                    *command = Some(Command::PauseResume);
                }
                let can_start = self.can_start() && self.dialog == Dialog::None;
                let start = if can_start {
                    Button::new(RichText::new("Start").color(palette.content).font(theme::bold(13.5))).fill(ui.visuals().strong_text_color())
                } else {
                    Button::new("Start")
                };
                if ui.add_enabled(can_start, start.min_size(vec2(84.0, 28.0))).on_hover_text(format!("Transfer the ticked files. ({})", key(ui, &START))).on_disabled_hover_text("Transfer the ticked files.").clicked() {
                    *command = Some(Command::Start);
                }
            });
        });
    }

    // ---- Sheets ----

    fn dialogs(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>) {
        let dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        let mut next = dialog.clone();
        match dialog {
            Dialog::None => {}
            Dialog::Password { creating, mut password, mut again, error, then } => {
                let mut ok = false;
                let mut cancel = false;
                let filled = !password.is_empty() && (!creating || !again.is_empty());
                let focus_second = std::mem::take(&mut self.focus_second);
                let closed = modal(ui, "password", SHEET, |ui| {
                    sheet_title(ui, if creating { "Choose an Administrator Password" } else { "Unlock Saved Servers" });
                    grey(ui, if creating { "It locks the sign-ins this app saves. You type it when the app starts." } else { "Type the Administrator Password to use the servers you saved." });
                    ui.add_space(14.0);
                    field_label(ui, "Administrator Password");
                    let p = ui.add(egui::TextEdit::singleline(&mut password).password(true).desired_width(f32::INFINITY));
                    p.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, "Administrator Password"));
                    let second_error = error.as_deref() == Some(DIFFER);
                    if !second_error && password.is_empty() && !p.has_focus() {
                        p.request_focus();
                    }
                    let mut enter = p.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && filled;
                    match (&error, creating) {
                        (Some(e), _) if !second_error => problem(ui, e),
                        (_, true) => grey(ui, RULE_8),
                        _ => {}
                    }
                    if creating {
                        ui.add_space(10.0);
                        field_label(ui, "Type it again");
                        let a = ui.add(egui::TextEdit::singleline(&mut again).password(true).desired_width(f32::INFINITY));
                        a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, "Type it again"));
                        if focus_second {
                            a.request_focus();
                        }
                        enter = a.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && filled;
                        if second_error {
                            problem(ui, DIFFER);
                        }
                    }
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        let hover = if creating { "Lock the saved servers with this password." } else { "Open the saved servers." };
                        if default_button(ui, if creating { "Save" } else { "Unlock" }, filled).on_hover_text(hover).on_disabled_hover_text("Type the password first.").clicked() || enter {
                            ok = true;
                        }
                        let hover = if creating { "Keep this sign-in for this run only; nothing is saved." } else { "Carry on without the saved servers." };
                        if ui.add(Button::new("Cancel").min_size(BUTTON)).on_hover_text(hover).clicked() {
                            cancel = true;
                        }
                    });
                });
                // A second error keeps the first field; any other empties both (they were emptied when it was made).
                next = Dialog::Password { creating, password: password.clone(), again: again.clone(), error, then: then.clone() };
                if cancel || closed {
                    next = Dialog::None;
                    if self.google_after_unlock.take().is_some() {
                        self.dialog = Dialog::None;
                        self.open_google();
                        return;
                    }
                    if let (true, Some(saved)) = (creating, then) {
                        self.dialog = Dialog::None;
                        self.keep_for_this_run(saved);
                        return;
                    }
                } else if ok {
                    self.dialog = Dialog::None;
                    self.password_entered(creating, password, again, then);
                    return;
                }
            }
            Dialog::SignIn(mut form) => {
                let mut submit = false;
                let mut check = false;
                let mut cancel = false;
                let closed = modal(ui, "sign-in", SHEET, |ui| {
                    sheet_title(ui, "Sign In to Immich");
                    ui.add_space(4.0);
                    field_label(ui, "Server URL");
                    let url = ui.add(egui::TextEdit::singleline(&mut form.url).hint_text("https://photos.example.net").desired_width(f32::INFINITY));
                    url.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Server URL"));
                    if url.lost_focus() && form.url.trim() != form.checked {
                        check = true;
                    }
                    if url.changed() && form.check != Check::Checking {
                        form.check = Check::NotYet;
                    }
                    match &form.check {
                        Check::NotYet => {}
                        Check::Checking => grey(ui, "Checking the server…"),
                        Check::Found(v) => fine(ui, &format!("Server found: Immich {v}")),
                        // The plain sentence in the sheet; the network's own detail in its hover text.
                        Check::Failed(e) => match e.split_once(" (") {
                            Some((plain, detail)) => {
                                let r = ui.scope(|ui| problem(ui, &format!("{plain}."))).response;
                                r.on_hover_text(detail.trim_end_matches(['.', ')']));
                            }
                            None => problem(ui, e),
                        },
                    }
                    ui.add_space(10.0);
                    field_label(ui, "Email");
                    let email = ui.add(egui::TextEdit::singleline(&mut form.email).hint_text("name@example.net").desired_width(f32::INFINITY));
                    email.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Email"));
                    ui.add_space(10.0);
                    field_label(ui, "Password");
                    let pw = ui.add(egui::TextEdit::singleline(&mut form.password).password(true).desired_width(f32::INFINITY));
                    pw.widget_info(|| egui::WidgetInfo::labeled(egui::Role::PasswordInput, true, "Password"));
                    if pw.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        submit = true;
                    }
                    if let Some(e) = &form.error {
                        problem(ui, e);
                    }
                    ui.add_space(10.0);
                    field_label(ui, "Name");
                    let name = ui.add(egui::TextEdit::singleline(&mut form.name).hint_text("Filled from the server’s address").desired_width(f32::INFINITY));
                    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Name"));
                    name.on_hover_text("The name the server is listed under in the app.");
                    ui.add_space(12.0);
                    let trust = ui.checkbox(&mut form.trust, "Trust this server’s self-signed certificate");
                    if trust.changed() {
                        check = true;
                    }
                    trust.on_hover_text("Accept this server’s own certificate. Only do this for a server you run yourself.");
                    if form.trust {
                        grey(ui, "Anyone between you and this server could read what is sent. Use it only on your own network.");
                    }
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        let ready = !form.busy && !form.url.trim().is_empty() && !form.email.trim().is_empty() && !form.password.is_empty();
                        let label = if form.busy { "Signing In…" } else { "Sign In" };
                        if default_button(ui, label, ready).on_hover_text("Check the password and save this server.").on_disabled_hover_text("Fill in the address, email and password first.").clicked() {
                            submit = true;
                        }
                        if ui.add(Button::new("Cancel").min_size(BUTTON)).on_hover_text("Close without saving.").clicked() {
                            cancel = true;
                        }
                    });
                });
                if cancel || closed {
                    next = Dialog::None;
                } else {
                    if submit && !form.busy && !form.url.trim().is_empty() && !form.email.trim().is_empty() && !form.password.is_empty() {
                        self.sign_in_submit(&mut form);
                    } else if check {
                        self.sign_in_check(&mut form);
                    }
                    next = Dialog::SignIn(form);
                }
            }
            Dialog::Servers => {
                let mut servers: Vec<SavedServer> = self.vault.as_ref().map(|(_, s)| s.servers.clone()).unwrap_or_default();
                let current = self.vault.as_ref().and_then(|(_, s)| s.current.clone());
                // The server in use first, then the others as saved.
                servers.sort_by_key(|s| current.as_deref() != Some(s.name.as_str()));
                let locked = self.server_state == ServerState::Locked;
                let running = self.running();
                let palette = theme::of(ui);
                let closed = modal(ui, "servers", SERVERS_SHEET, |ui| {
                    sheet_title(ui, "Servers");
                    ui.add_space(4.0);
                    let list = egui::Frame::new().fill(palette.content).stroke(Stroke::new(1.0, palette.separator)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(14, 4));
                    list.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if locked {
                            ui.add_space(10.0);
                            ui.label("Your saved servers are locked.");
                            if ui.button("Unlock Saved Servers…").on_hover_text("Type the Administrator Password.").clicked() {
                                *command = Some(Command::Unlock);
                            }
                            ui.add_space(10.0);
                        } else if servers.is_empty() {
                            ui.add_space(22.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("No saved servers yet.").font(theme::bold(13.5)).color(ui.visuals().strong_text_color()));
                                grey(ui, "Sign in to an Immich server and it is kept here.");
                            });
                            ui.add_space(22.0);
                        }
                        for (n, s) in servers.iter().enumerate() {
                            if n > 0 {
                                let r = ui.available_rect_before_wrap();
                                ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, palette.separator));
                            }
                            let on = current.as_deref() == Some(s.name.as_str());
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let (dot, _) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::hover());
                                if on {
                                    ui.painter().circle_filled(dot.center(), 4.5, ui.visuals().strong_text_color());
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&s.name).font(theme::bold(13.5)));
                                        if on {
                                            ui.label(RichText::new("In use").color(palette.secondary));
                                        }
                                    });
                                    grey(ui, &format!("{} · {}", s.url, s.email));
                                });
                                button_row(ui, |ui| {
                                    if ui.add_enabled(!running, Button::new("Sign Out").min_size(BUTTON)).on_hover_text("Sign out on this server and forget its sign-in.").clicked() {
                                        *command = Some(Command::SignOut(s.name.clone()));
                                    }
                                    let hover = if on { "This server is in use." } else { "Use this server for transfers." };
                                    if ui.add_enabled(!on && !running, Button::new("Use").min_size(BUTTON)).on_hover_text(hover).on_disabled_hover_text(hover).clicked() {
                                        *command = Some(Command::UseServer(s.name.clone()));
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }
                    });
                    buttons_gap(ui);
                    ui.horizontal(|ui| {
                        if ui.add_enabled(!running, Button::new("Sign In…").min_size(BUTTON)).on_hover_text("Add an Immich server: its address, your email and password.").clicked() {
                            *command = Some(Command::SignIn);
                        }
                        button_row(ui, |ui| {
                            if default_button(ui, "Done", true).on_hover_text("Close.").clicked() {
                                next = Dialog::None;
                            }
                        });
                    });
                });
                if closed {
                    next = Dialog::None;
                }
            }
            Dialog::Settings => {
                let mut appearance = self.settings.appearance;
                let root = tilde(&self.data.root);
                let closed = modal(ui, "settings", SHEET, |ui| {
                    sheet_title(ui, "Settings");
                    ui.add_space(4.0);
                    field_label(ui, "Appearance");
                    let options = [(Appearance::System, "As the System"), (Appearance::Light, "Light"), (Appearance::Dark, "Dark")];
                    let chosen = options.iter().position(|(a, _)| *a == appearance).unwrap_or(0);
                    if let Some(i) = segments(ui, &options.map(|(_, w)| w), chosen, "Light or dark, or the same as the system; the app remembers it.") {
                        appearance = options[i].0;
                    }
                    ui.add_space(16.0);
                    field_label(ui, "Data");
                    ui.label(&root).on_hover_text(self.data.root.display().to_string());
                    grey(ui, "Saved servers, the record of past transfers, these settings.");
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        if default_button(ui, "Done", true).on_hover_text("Close. Changes apply at once.").clicked() {
                            next = Dialog::None;
                        }
                    });
                });
                if appearance != self.settings.appearance {
                    *command = Some(Command::Appear(appearance));
                }
                if closed {
                    next = Dialog::None;
                }
            }
            Dialog::About => {
                let icon = self.icon.get_or_insert_with(|| {
                    let rgba = eframe::icon_data::from_png_bytes(ICON_PNG).ok();
                    let image = match rgba {
                        Some(i) => egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba),
                        None => egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
                    };
                    ui.ctx().load_texture("app-icon", image, egui::TextureOptions::LINEAR)
                });
                let icon = icon.clone();
                let self_version = self.version;
                let closed = modal(ui, "about", SHEET, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(4.0);
                        ui.add(egui::Image::new((icon.id(), vec2(64.0, 64.0))).alt_text("Gallery Syncher’s icon"));
                        ui.add_space(8.0);
                        ui.label(RichText::new(APP_NAME).font(theme::bold(17.0)).color(ui.visuals().strong_text_color()));
                        grey(ui, &format!("Version {}", self_version));
                        ui.add_space(10.0);
                        ui.scope(|ui| {
                            ui.set_max_width(380.0);
                            ui.add(egui::Label::new(TAGLINE).wrap());
                        });
                        ui.add_space(10.0);
                        grey(ui, &format!("By {AUTHOR}. A testing app, provided as is."));
                        buttons_gap(ui);
                        if default_button(ui, "Done", true).on_hover_text("Close.").clicked() {
                            next = Dialog::None;
                        }
                    });
                });
                if closed {
                    next = Dialog::None;
                }
            }
            Dialog::Help => {
                let closed = modal(ui, "help", SHEET, |ui| {
                    sheet_title(ui, &format!("{APP_NAME} Help"));
                    for (n, line) in [
                        "Sign in to your Immich server with the picker at the top left.",
                        "Choose From and To, or drop files or folders on the window.",
                        "The figures show what will be transferred, and what the destination already has.",
                        "Untick files you want to skip, then Start. Pause lets the files in progress finish; Cancel stops after them.",
                        "Hover over a failed file to see why; Retry Failed tries every failed file again.",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.add_space(8.0);
                        ui.horizontal_top(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(22.0, 18.0), Sense::hover());
                            let palette = theme::of(ui);
                            ui.painter().circle(r.center(), 10.5, palette.content, Stroke::new(1.0, palette.separator), );
                            ui.painter().text(r.center(), Align2::CENTER_CENTER, (n + 1).to_string(), theme::bold(12.0), ui.visuals().strong_text_color());
                            ui.add_space(6.0);
                            ui.add(egui::Label::new(*line).wrap());
                        });
                    }
                    ui.add_space(12.0);
                    notice_line(ui, "Your files are only ever copied: never changed or deleted, here or at the destination.");
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        if default_button(ui, "Done", true).on_hover_text("Close.").clicked() {
                            next = Dialog::None;
                        }
                    });
                });
                if closed {
                    next = Dialog::None;
                }
            }
            Dialog::Restore(file) => {
                let mut go = false;
                let closed = modal(ui, "restore", SHEET, |ui| {
                    sheet_title(ui, "Restore App Data?");
                    ui.label(format!("The saved servers and the record of past transfers will be replaced by the ones in {}. The saved servers then open with the Administrator Password they were locked with.", file.display()));
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        if ui.add(Button::new("Restore").min_size(BUTTON)).on_hover_text("Replace the app’s data with the backup.").clicked() {
                            go = true;
                        }
                        if default_button(ui, "Cancel", true).on_hover_text("Keep the app’s data as it is.").clicked() {
                            next = Dialog::None;
                        }
                    });
                });
                if closed {
                    next = Dialog::None;
                }
                if go {
                    next = match self.data.restore(&file) {
                        Ok(()) => {
                            self.vault = None;
                            self.server = None;
                            self.load();
                            self.dialog.clone()
                        }
                        Err(e) => Dialog::Message("Not restored".into(), e),
                    };
                }
            }
            Dialog::GoogleAccount(sheet) => {
                let (client, account) = self.google_parts();
                let waiting = self.google_wait.is_some();
                let mut act: Option<GoogleAct> = None;
                // A client file dropped on the sheet is imported, as Import Client File… does.
                let dropped = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| !p.as_os_str().is_empty()));
                if let (Some(file), false) = (dropped, waiting) {
                    act = Some(GoogleAct::Import(file));
                }
                if !waiting && ui.ctx().input_mut(|i| i.consume_shortcut(&OPEN)) {
                    act = Some(GoogleAct::Pick);
                }
                let closed = modal(ui, "google-account", SERVERS_SHEET, |ui| {
                    sheet_title(ui, "Google Account");
                    grey(ui, "Sending to Google Photos or Google Drive and reading Takeout from Google Drive need your own Google Cloud client. It is free and made once, in about ten minutes.");
                    ui.add_space(14.0);
                    field_label(ui, "Google Cloud client");
                    match &client {
                        None => {
                            google_box(ui, RowIcon::Hollow, "No client imported", None, |ui| {
                                row_title(ui, "No client imported");
                                ui.label("The .json file Google Cloud gives you (step 6 of the guide).");
                            }, |ui| {
                                if ui.add_enabled(!waiting, Button::new("Import Client File…").min_size(WIDE_BUTTON)).on_hover_text(format!("Choose the .json file you downloaded from Google Cloud. You can also drop it here. ({})", keys(ui, &OPEN))).clicked() {
                                    act = Some(GoogleAct::Pick);
                                }
                            });
                        }
                        Some(c) => {
                            let id = short_id(&c.client_id);
                            let hover = format!("The Google Cloud project and client ID you imported; the full client ID: {}", c.client_id);
                            google_box(ui, RowIcon::Filled, &c.project_id, Some(&hover), |ui| {
                                let mut job = egui::text::LayoutJob::default();
                                job.append(&c.project_id, 0.0, egui::TextFormat { font_id: theme::bold(13.5), color: ui.visuals().strong_text_color(), ..Default::default() });
                                job.append("Project", 14.0, egui::TextFormat::simple(FontId::proportional(13.5), theme::of(ui).secondary));
                                ui.label(job);
                                ui.label(format!("Client ID {id}"));
                            }, |ui| {
                                let r = ui.add_enabled(!waiting, Button::new("Replace Client File…").min_size(WIDE_BUTTON));
                                let hover = "Import another client file. You'll need to sign in to Google again.";
                                if r.on_hover_text(hover).on_disabled_hover_text(hover).clicked() {
                                    act = Some(GoogleAct::Pick);
                                }
                            });
                        }
                    }
                    if let Some(e) = &sheet.file_error {
                        ui.add_space(2.0);
                        problem(ui, e);
                    }
                    ui.add_space(16.0);
                    field_label(ui, "Google account");
                    let sign_in_button = |ui: &mut egui::Ui, act: &mut Option<GoogleAct>, enabled: bool| {
                        let hover = "Opens Google's sign-in page in your browser.";
                        if ui.add_enabled(enabled, Button::new("Sign In with Google…").min_size(WIDE_BUTTON)).on_hover_text(hover).on_disabled_hover_text("Import a client file first.").clicked() {
                            *act = Some(GoogleAct::SignIn);
                        }
                    };
                    if waiting {
                        google_box(ui, RowIcon::Spinner, "Waiting for the browser…", None, |ui| {
                            row_title(ui, "Waiting for the browser…");
                            ui.label("Finish signing in on the Google page that opened.");
                        }, |ui| {
                            if ui.add(Button::new("Cancel").min_size(BUTTON_96)).on_hover_text(format!("Stop waiting for the browser; nothing is saved. ({})", keys(ui, &CANCEL))).clicked() {
                                act = Some(GoogleAct::Cancel);
                            }
                            if ui.add(Button::new("Copy Link").min_size(BUTTON_96)).on_hover_text("Copy the sign-in address, to open it in a browser yourself.").clicked() {
                                act = Some(GoogleAct::CopyLink);
                            }
                        });
                    } else if account.is_some() {
                        let hover = "What the app can do. In Google Photos it sees only what it added; in Drive it can read your files, looks only for Takeout archives, and changes only what it made.";
                        google_box(ui, RowIcon::Filled, "Signed in to Google", Some(hover), |ui| {
                            row_title(ui, "Signed in to Google");
                            ui.add_space(6.0);
                            // Rows as tall as a line of text, not as a button.
                            ui.spacing_mut().interact_size.y = 18.0;
                            ui.spacing_mut().item_spacing.y = 4.0;
                            for line in ["Adds photos and videos to Google Photos, in albums it makes", "Saves files in its own Syncher folder in Google Drive", "Reads your Takeout archives in Google Drive"] {
                                // The tick at the top left, the line wrapping beside it (wider text off the Mac).
                                ui.horizontal_top(|ui| {
                                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                                    tick(ui, r.center());
                                    ui.add(egui::Label::new(line).wrap());
                                });
                            }
                        }, |ui| {
                            if ui.add(Button::new("Sign Out").min_size(BUTTON_96)).on_hover_text("Sign out here and cancel the app's access at Google. Nothing is deleted.").clicked() {
                                act = Some(GoogleAct::SignOut);
                            }
                        });
                    } else if let Some(why) = &sheet.ended {
                        google_box(ui, RowIcon::Problem, "Not signed in", None, |ui| {
                            row_title(ui, "Not signed in");
                            ui.add(egui::Label::new(why.as_str()).wrap());
                        }, |ui| sign_in_button(ui, &mut act, true));
                    } else {
                        let line = if client.is_some() { "You sign in on Google's own page, in your browser." } else { "Import a client file first." };
                        google_box(ui, RowIcon::Hollow, "Not signed in", None, |ui| {
                            row_title(ui, "Not signed in");
                            ui.label(line);
                        }, |ui| sign_in_button(ui, &mut act, client.is_some()));
                    }
                    if let Some(ends) = account.as_ref().and_then(|a| a.ends_at).filter(|_| !waiting) {
                        let day = chrono::DateTime::from_timestamp(ends, 0).map(|d| d.with_timezone(&chrono::Local).format("%-d %B").to_string()).unwrap_or_default();
                        ui.add_space(16.0);
                        let text = format!("Your client is in Testing, so Google ends this sign-in after 7 days (on {day}). Publishing it in Google Cloud stops that; the guide shows how.");
                        let r = ui.scope(|ui| notice_line(ui, &text)).response;
                        r.on_hover_text("Google Cloud, Audience, Publish app: then the sign-in lasts.");
                    }
                    buttons_gap(ui);
                    ui.horizontal(|ui| {
                        if ui.add(Button::new("Setup Guide").min_size(vec2(106.0, BUTTON.y))).on_hover_text("Open the step-by-step guide to making your Google Cloud client, in your browser.").clicked() {
                            act = Some(GoogleAct::Guide);
                        }
                        button_row(ui, |ui| {
                            let palette = theme::of(ui);
                            let done = Button::new(RichText::new("Done").color(palette.content).font(theme::bold(13.5))).fill(ui.visuals().strong_text_color()).min_size(BUTTON_96);
                            if ui.add(done).on_hover_text(format!("Close. ({})", keys(ui, &START))).clicked() {
                                act = Some(GoogleAct::Done);
                            }
                        });
                    });
                    if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        act = Some(GoogleAct::Done);
                    }
                });
                // esc: while waiting, it stops waiting (Cancel's key); otherwise it closes, as Done.
                if closed && act.is_none() {
                    act = Some(if waiting { GoogleAct::Cancel } else { GoogleAct::Done });
                }
                next = Dialog::GoogleAccount(sheet);
                self.dialog = next.clone();
                match act {
                    None => {}
                    Some(GoogleAct::Pick) => {
                        if let Some(file) = rfd::FileDialog::new().set_title("Import Client File").add_filter("Google client file", &["json"]).pick_file() {
                            self.google_import(&file);
                        }
                    }
                    Some(GoogleAct::Import(file)) => self.google_import(&file),
                    Some(GoogleAct::SignIn) => self.google_sign_in(),
                    Some(GoogleAct::CopyLink) => {
                        if let Some(url) = self.google_link() {
                            ui.ctx().copy_text(url);
                        }
                    }
                    Some(GoogleAct::Cancel) => self.google_cancel(),
                    Some(GoogleAct::SignOut) => self.google_sign_out(),
                    Some(GoogleAct::Guide) => self.google_guide(),
                    Some(GoogleAct::Done) => {
                        self.google_cancel();
                        self.dialog = Dialog::None;
                        self.route_changed();
                    }
                }
                return;
            }
            Dialog::Message(title, text) => {
                let closed = modal(ui, "message", SHEET, |ui| {
                    sheet_title(ui, &title);
                    ui.label(&text);
                    buttons_gap(ui);
                    button_row(ui, |ui| {
                        if default_button(ui, "OK", true).on_hover_text("Close.").clicked() {
                            next = Dialog::None;
                        }
                    });
                });
                if closed {
                    next = Dialog::None;
                }
            }
        }
        if self.dialog == Dialog::None {
            self.dialog = next;
        }
    }
}

// ---- Small pieces ----

/// A shortcut as the menus and hover texts show it; on the Mac, Return, Escape and ⌘? as its menus write them.
fn keys(ui: &egui::Ui, s: &KeyboardShortcut) -> String {
    if ui.ctx().os() == egui::os::OperatingSystem::Mac {
        match *s {
            START => return "↩".into(),
            CANCEL => return "esc".into(),
            HELP => return "⌘?".into(),
            _ => {}
        }
    }
    // Elsewhere the signs GNOME and Windows menus show ("Ctrl+,"), not egui's key names ("Ctrl+Comma").
    ui.ctx().format_shortcut(s).replace("Shift+Slash", "?").replace("Comma", ",").replace("Slash", "/")
}

/// 12,480.
pub fn count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// "About 2 h 10 min left".
pub fn time_left(secs: f64) -> String {
    let m = (secs / 60.0).round() as u64;
    if secs < 60.0 {
        "Less than a minute left".into()
    } else if m < 60 {
        format!("About {m} min left")
    } else {
        format!("About {} h {} min left", m / 60, m % 60)
    }
}

/// The host name from a URL, for a server's default name.
pub fn host(url: &str) -> String {
    let u = normalise_url(url);
    let rest = u.split_once("://").map(|(_, r)| r).unwrap_or(&u);
    rest.split(['/', ':']).next().unwrap_or(rest).to_string()
}

fn sort_hover(c: SortColumn) -> &'static str {
    match c {
        SortColumn::Name => "Sort by name, A to Z; click again for Z to A.",
        SortColumn::Size => "Sort by size, smallest first; click again for largest first.",
        SortColumn::State => "Sort by state: waiting, active, done, already there, failed; click again to turn it round.",
        SortColumn::Date => "Sort by the date inside each file, oldest first; click again for newest first.",
    }
}

/// The Date column: the date inside the file, else the one the source knows, else the file's modified time.
fn shown_date(a: &gs_core::asset::Asset) -> String {
    a.shown_date().format("%-d %b %Y %H:%M").to_string()
}

/// Orders the list's rows (indexes into `items`) by a column; equal rows keep the source's order.
fn sort_rows(rows: &mut [usize], items: &[transfer::Item], sort: Sort, by_name: bool) {
    let rank = |s: &Status| match s {
        Status::Waiting => 0,
        Status::Active(..) => 1,
        Status::Done => 2,
        Status::AlreadyThere => 3,
        Status::Failed(_) => 4,
    };
    let name = |n: usize| {
        let a = &items[n].asset;
        if by_name { a.filename.to_lowercase() } else { a.relative.to_lowercase() }
    };
    // Stable: equal rows keep the source's order either way round. Each key is worked out once per row.
    fn by<K: Ord>(rows: &mut [usize], descending: bool, key: impl Fn(usize) -> K) {
        if descending {
            rows.sort_by_cached_key(|&n| std::cmp::Reverse(key(n)));
        } else {
            rows.sort_by_cached_key(|&n| key(n));
        }
    }
    match sort.column {
        SortColumn::Name => by(rows, sort.descending, name),
        SortColumn::Size => by(rows, sort.descending, |n| items[n].asset.size),
        SortColumn::State => by(rows, sort.descending, |n| rank(&items[n].status)),
        SortColumn::Date => by(rows, sort.descending, |n| items[n].asset.shown_date()),
    }
}

fn state_words(s: &Status, text: Color32, weak: Color32) -> (String, Color32) {
    match s {
        Status::Waiting => ("Waiting".into(), weak),
        Status::Active(what, _) => (what.clone(), weak),
        Status::Done => ("Done".into(), weak),
        Status::AlreadyThere => ("Already there".into(), weak),
        Status::Failed(why) => (format!("Failed: {}", short_reason(why)), text),
    }
}

/// The hover preview's tile: a fixed 160-point square in the card colour, with the picture fitted inside (a video's
/// with a play mark and its length), empty while loading, or the photo or film mark when there is no picture.
fn preview_tile(ui: &mut egui::Ui, asset: &gs_core::asset::Asset, preview: &crate::thumbs::Preview) {
    use crate::thumbs::Preview;
    use gs_core::asset::Kind;
    let palette = theme::of(ui);
    let (tile, response) = ui.allocate_exact_size(vec2(160.0, 160.0), Sense::hover());
    let p = ui.painter();
    p.rect(tile, 4.0, palette.card, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
    let video = asset.kind == Kind::Video;
    let label = match preview {
        Preview::Ready(texture) => {
            let size = texture.size_vec2();
            let scale = (158.0 / size.x).min(158.0 / size.y);
            let shown = egui::Rect::from_center_size(tile.center(), size * scale);
            p.image(texture.id(), shown, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            if video {
                // The pill: a play mark, and the length when known.
                let length = asset.duration_ms.map(clock);
                let font = theme::bold(11.5);
                let text_w = length.as_ref().map(|l| ui.painter().layout_no_wrap(l.clone(), font.clone(), Color32::WHITE).size().x + 4.0).unwrap_or(0.0);
                let pill = egui::Rect::from_min_max(pos2(shown.right() - 6.0 - 22.0 - text_w, shown.bottom() - 6.0 - 20.0), shown.right_bottom() - vec2(6.0, 6.0));
                p.rect_filled(pill, 10.0, Color32::from_black_alpha(170));
                let c = pos2(pill.left() + 12.0, pill.center().y);
                p.add(egui::Shape::convex_polygon(vec![c + vec2(-3.5, -5.0), c + vec2(5.5, 0.0), c + vec2(-3.5, 5.0)], Color32::WHITE, Stroke::NONE));
                if let Some(l) = length {
                    p.text(pos2(pill.left() + 21.0, pill.center().y), Align2::LEFT_CENTER, l, font, Color32::WHITE);
                }
            }
            format!("Preview of {}", asset.filename)
        }
        Preview::Loading => format!("Loading the preview of {}", asset.filename),
        Preview::None => {
            let stroke = Stroke::new(1.5, palette.secondary.gamma_multiply(0.6));
            let c = tile.center();
            let frame = egui::Rect::from_center_size(c, vec2(44.0, 34.0));
            p.rect_stroke(frame, 4.0, stroke, egui::StrokeKind::Middle);
            if video {
                // A film mark: the frame with a play mark inside.
                p.add(egui::Shape::convex_polygon(vec![c + vec2(-5.0, -8.0), c + vec2(9.0, 0.0), c + vec2(-5.0, 8.0)], Color32::TRANSPARENT, stroke));
            } else {
                // A photo mark: hills and a sun.
                p.line(vec![frame.left_bottom() + vec2(4.0, -5.0), c + vec2(-6.0, 1.0), c + vec2(2.0, 8.0), c + vec2(9.0, 3.0), frame.right_bottom() + vec2(-4.0, -5.0)], stroke);
                p.circle_stroke(c + vec2(10.0, -7.0), 3.5, stroke);
            }
            format!("No preview of {}", asset.filename)
        }
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &label));
}

/// A video's length as a clock shows it: `0:07`, `1:42`, `1:02:10`.
fn clock(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// The short reason for the State column; the full message is in the row's hover text.
fn short_reason(why: &str) -> String {
    let w = why.strip_prefix("Failed after 3 tries. ").unwrap_or(why);
    if let Some(rest) = w.strip_prefix("The server answered ") {
        let code: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let meaning = match code.as_str() {
            "400" => "refused",
            "401" | "403" => "not allowed",
            "404" => "not found",
            "413" => "too large",
            "429" => "too many requests",
            c if c.starts_with('5') => "server error",
            _ => "",
        };
        return if meaning.is_empty() { format!("server answered {code}") } else { format!("server answered {code} ({meaning})") };
    }
    w.trim_end_matches('.').to_string()
}

/// The row's state icon: a hollow circle (waiting), an arc (hashing), an arrow (sending), a filled tick (done),
/// a hollow tick (already there), an exclamation mark (failed).
fn state_icon(ui: &egui::Ui, c: egui::Pos2, s: &Status) {
    let col = ui.visuals().text_color();
    let r = 7.0;
    let stroke = Stroke::new(1.3, col);
    let p = ui.painter();
    match s {
        Status::Waiting => {
            p.circle_stroke(c, r, Stroke::new(1.3, theme::of(ui).secondary));
        }
        Status::Active(what, _) if what == "Hashing" => {
            let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + i as f32 / 20.0 * std::f32::consts::PI * 1.4;
                c + vec2(a.cos(), a.sin()) * r
            }).collect();
            p.add(egui::Shape::line(pts, stroke));
        }
        Status::Active(..) => {
            p.circle_stroke(c, r, stroke);
            p.line_segment([c + vec2(0.0, 4.0), c + vec2(0.0, -4.0)], stroke);
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(-3.0, -1.0)], stroke);
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(3.0, -1.0)], stroke);
        }
        Status::Done => {
            p.circle_filled(c, r, col);
            let bg = theme::of(ui).content;
            p.line_segment([c + vec2(-3.5, 0.0), c + vec2(-1.0, 2.8)], Stroke::new(1.6, bg));
            p.line_segment([c + vec2(-1.0, 2.8), c + vec2(3.8, -2.8)], Stroke::new(1.6, bg));
        }
        Status::AlreadyThere => {
            let weak = Stroke::new(1.3, theme::of(ui).secondary);
            p.circle_stroke(c, r, weak);
            p.line_segment([c + vec2(-3.5, 0.0), c + vec2(-1.0, 2.8)], weak);
            p.line_segment([c + vec2(-1.0, 2.8), c + vec2(3.8, -2.8)], weak);
        }
        Status::Failed(_) => {
            p.circle_stroke(c, r, stroke);
            p.line_segment([c + vec2(0.0, -4.0), c + vec2(0.0, 1.0)], Stroke::new(1.6, col));
            p.circle_filled(c + vec2(0.0, 3.6), 0.9, col);
        }
    }
}

/// Cuts a text that doesn't fit to "…".
fn elide(ui: &egui::Ui, text: &str, font: FontId, colour: Color32, width: f32, laid: Arc<egui::Galley>) -> Arc<egui::Galley> {
    if laid.rows.len() <= 1 {
        return laid;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

/// The pickers' drop-down mark: a thin chevron, as on the server picker.
fn combo_chevron(ui: &egui::Ui, rect: egui::Rect, visuals: &egui::style::WidgetVisuals, _open: bool) {
    chevron(ui, rect.center(), visuals.fg_stroke.color);
}

/// A row's tick box: filled with a white tick when on, an outline when off.
fn tick_box(ui: &egui::Ui, rect: egui::Rect, on: bool, enabled: bool) {
    let mut colour = ui.visuals().strong_text_color();
    if !enabled {
        colour = colour.gamma_multiply(0.5);
    }
    let r = egui::Rect::from_center_size(rect.center(), vec2(15.0, 15.0));
    if on {
        ui.painter().rect_filled(r, 3.0, colour);
        let bg = theme::of(ui).content;
        let c = r.center();
        ui.painter().line_segment([c + vec2(-4.0, 0.2), c + vec2(-1.2, 3.2)], Stroke::new(1.8, bg));
        ui.painter().line_segment([c + vec2(-1.2, 3.2), c + vec2(4.2, -3.2)], Stroke::new(1.8, bg));
    } else {
        ui.painter().rect_stroke(r, 3.0, Stroke::new(1.2, theme::of(ui).secondary), egui::StrokeKind::Inside);
    }
}

fn chevron(ui: &egui::Ui, c: egui::Pos2, colour: Color32) {
    let s = Stroke::new(1.4, colour);
    ui.painter().line_segment([c + vec2(-4.5, -2.0), c + vec2(0.0, 2.5)], s);
    ui.painter().line_segment([c + vec2(0.0, 2.5), c + vec2(4.5, -2.0)], s);
}

/// A path with `~` for the home folder.
pub fn tilde(p: &std::path::Path) -> String {
    let home = gs_core::route::home().map(|h| h.display().to_string()).unwrap_or_default();
    tilde_in(&p.display().to_string(), &home)
}

fn tilde_in(s: &str, home: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    match s.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest.starts_with(['/', '\\'])) => format!("~{rest}"),
        _ => s.to_string(),
    }
}

/// A folder path shown like a field, `~` for the home folder.
/// `hint`: show the full path on hover (not while a sheet is open: egui lets hover texts through a sheet).
/// A path as shown in a field and in full in its hover text, or the text for none.
fn path_field(ui: &mut egui::Ui, shown: Option<(String, String)>, empty: &str, width: f32, hint: bool) {
    let palette = theme::of(ui);
    let (text, colour) = match &shown {
        Some((short, _)) => (short.clone(), ui.visuals().text_color()),
        None => (empty.to_string(), palette.secondary),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect(rect, 6.0, palette.content, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
    let mut job = egui::text::LayoutJob::simple_singleline(text.clone(), FontId::proportional(13.5), colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 16.0);
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left() + 8.0, rect.center().y - g.size().y / 2.0), g, colour);
    let full = shown.map(|(_, full)| full).unwrap_or_else(|| empty.to_string());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
    if hint {
        response.on_hover_text(full);
    }
}

fn notice_line(ui: &mut egui::Ui, text: &str) {
    let palette = theme::of(ui);
    egui::Frame::new().stroke(Stroke::new(1.0, palette.separator)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            let c = r.center();
            let s = Stroke::new(1.2, palette.secondary);
            ui.painter().circle_stroke(c, 6.5, s);
            ui.painter().line_segment([c + vec2(0.0, -0.5), c + vec2(0.0, 3.5)], s);
            ui.painter().circle_filled(c + vec2(0.0, -3.0), 0.8, palette.secondary);
            ui.add(egui::Label::new(RichText::new(text).color(palette.secondary)).wrap());
        });
    });
}

/// The notice line with one option at its right.
fn notice_with_option(ui: &mut egui::Ui, text: &str, option: &str, on: &mut bool, hover: &str, enabled: bool) {
    let palette = theme::of(ui);
    egui::Frame::new().fill(palette.card).stroke(Stroke::new(1.0, palette.separator)).corner_radius(6.0).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            let c = r.center();
            let s = Stroke::new(1.2, palette.secondary);
            ui.painter().circle_stroke(c, 6.5, s);
            ui.painter().line_segment([c + vec2(0.0, -0.5), c + vec2(0.0, 3.5)], s);
            ui.painter().circle_filled(c + vec2(0.0, -3.0), 0.8, palette.secondary);
            ui.label(RichText::new(text).color(palette.secondary));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled(enabled, egui::Checkbox::new(on, option)).on_hover_text(hover);
            });
        });
    });
}

/// The notice line with one button at its right (To = Google Photos with no sign-in). Returns whether it was clicked.
fn notice_with_button(ui: &mut egui::Ui, text: &str, button: &str, hover: &str) -> bool {
    let palette = theme::of(ui);
    let mut clicked = false;
    egui::Frame::new().fill(palette.card).stroke(Stroke::new(1.0, palette.separator)).corner_radius(6.0).inner_margin(egui::Margin { left: 10, right: 10, top: 4, bottom: 4 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            let c = r.center();
            let s = Stroke::new(1.2, palette.secondary);
            ui.painter().circle_stroke(c, 6.5, s);
            ui.painter().line_segment([c + vec2(0.0, -0.5), c + vec2(0.0, 3.5)], s);
            ui.painter().circle_filled(c + vec2(0.0, -3.0), 0.8, palette.secondary);
            ui.label(text);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new(button).min_size(vec2(84.0, 24.0))).on_hover_text(hover).clicked() {
                    clicked = true;
                }
            });
        });
    });
    clicked
}

/// The mark at the left of a Google Account row.
#[derive(Clone, Copy)]
enum RowIcon {
    Hollow,
    Filled,
    Spinner,
    Problem,
}

/// A Google Account box: the mark, two lines (or more) and the buttons at the right. `hover`: the row's hover text,
/// the box lit while the pointer is on its lines.
fn google_box(ui: &mut egui::Ui, icon: RowIcon, label: &str, hover: Option<&str>, body: impl FnOnce(&mut egui::Ui), buttons: impl FnOnce(&mut egui::Ui)) {
    let palette = theme::of(ui);
    let key = egui::Id::unique(("google-box", label));
    let last: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp(key));
    let lit = hover.is_some() && last.is_some_and(|r| ui.rect_contains_pointer(r));
    let mut lines = egui::Rect::NOTHING;
    let frame = egui::Frame::new().fill(if lit { palette.hover } else { palette.content }).stroke(Stroke::new(1.0, palette.separator)).corner_radius(8.0).inner_margin(egui::Margin { left: 12, right: 12, top: 9, bottom: 9 });
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.add_space(20.0 - ui.spacing().item_spacing.x);
            // The lines keep a fixed gap from the buttons (measured last frame), wrapping where the font is wider.
            let buttons_w: f32 = ui.ctx().data(|d| d.get_temp(key.with("buttons"))).unwrap_or(0.0);
            let room = (ui.available_width() - buttons_w - 24.0).max(120.0);
            let block = ui.vertical(|ui| {
                ui.set_max_width(room);
                ui.spacing_mut().item_spacing.y = 2.0;
                body(ui);
            });
            lines = block.response.rect;
            let c = pos2(lines.left() - 14.0, lines.top() + 9.0);
            let colour = ui.visuals().strong_text_color();
            match icon {
                RowIcon::Hollow => {
                    ui.painter().circle_stroke(c, 4.5, Stroke::new(1.3, theme::of(ui).secondary));
                }
                RowIcon::Filled => {
                    ui.painter().circle_filled(c, 4.5, colour);
                }
                RowIcon::Spinner => state_icon(ui, c, &Status::Active("Hashing".into(), 0.0)),
                RowIcon::Problem => state_icon(ui, c, &Status::Failed(String::new())),
            }
            let row = ui.allocate_ui_with_layout(vec2(ui.available_width(), BUTTON.y), Layout::right_to_left(Align::Center), |ui| {
                buttons(ui);
                ui.min_rect()
            });
            let used = row.inner.width();
            ui.ctx().data_mut(|d| d.insert_temp(key.with("buttons"), used));
        });
    });
    let rect = shown.response.rect;
    // The row's own area: its lines, the whole height of the box, not its buttons.
    let area = egui::Rect::from_min_max(rect.left_top(), pos2(lines.right() + 12.0, rect.bottom()));
    ui.ctx().data_mut(|d| d.insert_temp(key, area));
    if let Some(text) = hover {
        let r = ui.interact(area, key.with("hover"), Sense::hover());
        r.on_hover_text(text);
    }
}

/// A Google Account row's first line, in bold.
fn row_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(13.5)).color(ui.visuals().strong_text_color()));
}

/// A plain tick, for the lines saying what the Google sign-in lets the app do.
fn tick(ui: &egui::Ui, c: egui::Pos2) {
    let s = Stroke::new(1.4, theme::of(ui).secondary);
    ui.painter().line_segment([c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5)], s);
    ui.painter().line_segment([c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)], s);
}

/// A client ID shortened in the middle, as Google's console shows long IDs: its start, "…", its domain.
fn short_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().collect();
    if chars.len() <= 40 {
        return id.to_string();
    }
    let tail = "googleusercontent.com";
    let end = if id.ends_with(tail) { tail.chars().count() } else { 21 };
    format!("{}…{}", chars[..17].iter().collect::<String>(), chars[chars.len() - end..].iter().collect::<String>())
}

/// A line under a field saying what went wrong, with an exclamation mark.
fn problem(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        state_icon(ui, r.center(), &Status::Failed(String::new()));
        ui.add(egui::Label::new(text).wrap());
    });
}

/// A line under a field saying a check passed, with a filled tick.
fn fine(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        state_icon(ui, r.center(), &Status::Done);
        ui.add(egui::Label::new(RichText::new(text).color(theme::of(ui).secondary)).wrap());
    });
}

/// Sheet widths (design/layout.md, "Small sheets"): every sheet is the Sign In sheet's width, Servers… is wider.
const SHEET: f32 = 470.0;
const SERVERS_SHEET: f32 = 600.0;
const BUTTON: egui::Vec2 = vec2(84.0, 28.0);
/// The Google Account sheet's buttons, as wide as in its mockup.
const WIDE_BUTTON: egui::Vec2 = vec2(156.0, 28.0);
const BUTTON_96: egui::Vec2 = vec2(96.0, 28.0);
const WRONG_PASSWORD: &str = "Wrong Administrator Password.";
const DIFFER: &str = "The two passwords differ.";
const RULE_8: &str = "Use at least 8 characters.";

/// A sheet's title, at the top left.
fn sheet_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(theme::bold(17.0)).color(ui.visuals().strong_text_color()));
    ui.add_space(6.0);
}

/// A field's label, above it, in the secondary grey.
fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::of(ui).secondary));
}

/// A line of secondary text.
fn grey(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(theme::of(ui).secondary)).wrap());
}

/// The one gap above a sheet's buttons: 32 pt from the last line (with the spacing egui adds itself).
fn buttons_gap(ui: &mut egui::Ui) {
    ui.add_space(32.0 - ui.spacing().item_spacing.y);
}

/// A segmented control: the chosen segment raised, as the list's state filter. Returns the segment clicked.
fn segments(ui: &mut egui::Ui, labels: &[&str], chosen: usize, hover: &str) -> Option<usize> {
    let palette = theme::of(ui);
    let mut clicked = None;
    let frame = egui::Frame::new().fill(palette.card).stroke(Stroke::new(1.0, palette.separator)).corner_radius(7.0).inner_margin(2.0);
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, label) in labels.iter().enumerate() {
                let on = i == chosen;
                let font = if on { theme::bold(13.5) } else { FontId::proportional(13.5) };
                let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), ui.visuals().text_color());
                let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 30.0, 26.0), Sense::click());
                if on {
                    ui.painter().rect(rect, 5.0, palette.content, Stroke::new(1.0, palette.separator), egui::StrokeKind::Inside);
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 5.0, palette.capsule);
                } else if i > 0 && i - 1 != chosen {
                    ui.painter().vline(rect.left(), rect.y_range().shrink(6.0), Stroke::new(1.0, palette.separator));
                }
                let colour = if on { ui.visuals().strong_text_color() } else { ui.visuals().text_color() };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, *label, font, colour);
                response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, *label));
                if response.on_hover_text(hover).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// A sheet's button row, right to left. Its height is the buttons' own: a plain right-to-left layout takes all the
/// height left, which inside a sheet is last frame's, so the sheet would never shrink.
fn button_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), BUTTON.y), Layout::right_to_left(Align::Center), add);
}

/// The sheet's default button: filled with the text colour.
fn default_button(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    let palette = theme::of(ui);
    let b = if enabled { Button::new(RichText::new(label).color(palette.content).font(theme::bold(13.5))).fill(ui.visuals().strong_text_color()) } else { Button::new(label) };
    ui.add_enabled(enabled, b.min_size(vec2(84.0, 28.0)))
}

/// A sheet over the window. Returns whether it was dismissed (Esc or a click outside).
fn modal(ui: &mut egui::Ui, id: &'static str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    // A Mac sheet: it hangs from the top of the window, square at the top, rounded at the bottom.
    let r = ui.visuals().window_corner_radius.se;
    let frame = egui::Frame::popup(ui.style()).inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 20 }).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: r, se: r });
    let area = egui::Modal::default_area(egui::Id::unique(id)).anchor(Align2::CENTER_TOP, vec2(0.0, 0.0));
    egui::Modal::new(egui::Id::unique(id))
        .area(area)
        .frame(frame)
        .show(ui.ctx(), |ui| {
            // `width` is the whole sheet's, as the mockups measure it; the content is that less the margins.
            ui.set_width(width - 44.0);
            ui.set_max_width(width - 44.0);
            // A focused field's ring: the theme's selection stroke is white, invisible on a light sheet.
            if !ui.visuals().dark_mode {
                ui.visuals_mut().selection.stroke = Stroke::new(1.5, Color32::from_gray(0x8a));
            }
            add(ui);
        })
        .should_close()
}

/// The header's 📌 Keep on Top: an upright outline push pin, drawn so it needs no font; highlighted while on.
fn pin_button(ui: &mut egui::Ui, on: bool, shortcut: &str) -> egui::Response {
    let fill = if on { ui.visuals().selection.bg_fill } else { ui.visuals().widgets.inactive.weak_bg_fill };
    let response = ui.add(Button::new("     ").fill(fill).min_size(vec2(34.0, 30.0)));
    let color = if on { ui.visuals().selection.stroke.color } else { ui.visuals().widgets.inactive.fg_stroke.color };
    let c = response.rect.center();
    let stroke = Stroke::new(1.4, color);
    let p = ui.painter();
    // Head, body narrowing to a collar, the collar, and the needle.
    p.line_segment([c + vec2(-4.0, -7.5), c + vec2(4.0, -7.5)], stroke);
    p.line_segment([c + vec2(-2.5, -7.5), c + vec2(-2.5, -2.0)], stroke);
    p.line_segment([c + vec2(2.5, -7.5), c + vec2(2.5, -2.0)], stroke);
    p.line_segment([c + vec2(-2.5, -2.0), c + vec2(-5.5, 1.5)], stroke);
    p.line_segment([c + vec2(2.5, -2.0), c + vec2(5.5, 1.5)], stroke);
    p.line_segment([c + vec2(-5.5, 1.5), c + vec2(5.5, 1.5)], stroke);
    p.line_segment([c + vec2(0.0, 1.5), c + vec2(0.0, 8.0)], stroke);
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, "Keep on Top"));
    response.on_hover_text(format!("Keep this window above other windows. ({shortcut})"))
}

fn item(ui: &mut egui::Ui, command: &mut Option<Command>, value: Command, enabled: bool, label: &str, shortcut: &str, hover: &str) {
    let button = Button::new(label).shortcut_text(shortcut);
    if ui.add_enabled(enabled, button).on_hover_text(hover).on_disabled_hover_text(hover).clicked() {
        *command = Some(value);
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_read_plainly() {
        assert_eq!(count(12480), "12,480");
        assert_eq!(count(7), "7");
        assert_eq!(count(1_000_000), "1,000,000");
        assert_eq!(time_left(30.0), "Less than a minute left");
        assert_eq!(time_left(7800.0), "About 2 h 10 min left");
        assert_eq!(host("photos.family.lan:2283/"), "photos.family.lan");
        assert_eq!(host("http://10.0.0.5:2283"), "10.0.0.5");
        assert_eq!(short_reason("Failed after 3 tries. The server answered 413: Request Entity Too Large"), "server answered 413 (too large)");
        assert_eq!(short_reason("Failed after 3 tries. Failed: disk full"), "Failed: disk full");
    }

    #[test]
    fn the_home_folder_shows_as_a_tilde() {
        assert_eq!(tilde_in("/Users/me/Pictures", "/Users/me"), "~/Pictures");
        assert_eq!(tilde_in("/Users/me", "/Users/me/"), "~");
        assert_eq!(tilde_in("/Users/meg/x", "/Users/me"), "/Users/meg/x");
        assert_eq!(tilde_in(r"C:\Users\me\Pictures", r"C:\Users\me"), r"~\Pictures");
        assert_eq!(tilde_in(r"D:\Photos", r"C:\Users\me"), r"D:\Photos");
        assert_eq!(tilde_in("/x", ""), "/x");
    }

    #[test]
    fn a_client_id_is_shortened_in_the_middle() {
        assert_eq!(short_id("204815550123-q7m3k2vd8rj5bn0e1ha6.apps.googleusercontent.com"), "204815550123-q7m3…googleusercontent.com");
        assert_eq!(short_id("short.apps.googleusercontent.com"), "short.apps.googleusercontent.com");
    }

    #[test]
    fn filters_keep_their_states() {
        assert!(Filter::Active.keeps(&Status::Active("Hashing".into(), 0.0)));
        assert!(!Filter::Done.keeps(&Status::AlreadyThere));
        assert!(Filter::All.keeps(&Status::Failed("x".into())));
    }
}
