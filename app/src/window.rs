//! The window as a program: the size, title and icon of the native window, then the app inside it.

use crate::{ui::AppState, APP_NAME};

struct Window(AppState, #[cfg(target_os = "linux")] linux::Top, #[cfg(target_os = "linux")] linux::Scheme);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.draw(ui);
        #[cfg(target_os = "linux")]
        {
            self.1.follow(&mut self.0, ui.ctx());
            self.2.follow(ui.ctx());
        }
    }
}

/// Opens the window and returns when it closes (exits with 1 if it can't open).
pub fn run() {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("org.gallerysyncher.app") // the GNOME helper finds the window by it (keep_on_top::APP_ID)
        .with_inner_size([1000.0, 640.0])
        .with_min_inner_size([crate::ui::MIN_WIDTH, crate::ui::MIN_HEIGHT]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(crate::ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    // winit has file drag and drop on X11 only, not on Wayland: where an X display is there (GNOME's XWayland), the
    // window runs through it so dropped files and folders reach the app. Without one it opens on Wayland, no drops.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) {
        options.event_loop_builder = Some(Box::new(|builder| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            builder.with_x11();
        }));
    }
    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let mut state = AppState::new(&cc.egui_ctx, gs_core::store::DataDir::default_location());
            state.load();
            Ok(Box::new(Window(state, #[cfg(target_os = "linux")] Default::default(), #[cfg(target_os = "linux")] linux::Scheme::watch())))
        }),
    );
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// GNOME on Wayland ignores an app's own request to stay on top: the app's GNOME helper does it (`keep_on_top`).
#[cfg(target_os = "linux")]
mod linux {
    use crate::keep_on_top::{apply, message, Outcome};
    use crate::ui::{AppState, Dialog};
    use std::sync::{Arc, Mutex};

    /// Light or dark as GNOME has it. Under Wayland winit can't tell egui the system's appearance, so egui would
    /// stay dark; the desktop portal's `color-scheme` (0 no preference, 1 dark, 2 light) is read every second
    /// instead, which works inside the Flatpak too, and becomes egui's fallback for "System".
    pub struct Scheme {
        dark: Arc<std::sync::atomic::AtomicU8>,
        shown: u8,
        frame: Option<egui::Theme>,
    }

    impl Scheme {
        pub fn watch() -> Scheme {
            let dark = Arc::new(std::sync::atomic::AtomicU8::new(0));
            let seen = dark.clone();
            std::thread::spawn(move || {
                let Ok(bus) = zbus::blocking::Connection::session() else { return };
                loop {
                    if let Some(v) = color_scheme(&bus) {
                        seen.store(if v == 1 { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
                    }
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            });
            Scheme { dark, shown: 0, frame: None }
        }

        pub fn follow(&mut self, ctx: &egui::Context) {
            let now = self.dark.load(std::sync::atomic::Ordering::Relaxed);
            if now != 0 && now != self.shown {
                self.shown = now;
                ctx.options_mut(|o| o.fallback_theme = if now == 2 { egui::Theme::Dark } else { egui::Theme::Light });
                ctx.request_repaint();
            }
            // GNOME's title bar is drawn by the window itself under Wayland: give it the window's own appearance.
            let theme = ctx.theme();
            if self.frame != Some(theme) {
                self.frame = Some(theme);
                ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(match theme {
                    egui::Theme::Dark => egui::SystemTheme::Dark,
                    egui::Theme::Light => egui::SystemTheme::Light,
                }));
            }
            // Look again in a second, even while nothing else moves.
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    fn color_scheme(bus: &zbus::blocking::Connection) -> Option<u32> {
        let reply = bus
            .call_method(Some("org.freedesktop.portal.Desktop"), "/org/freedesktop/portal/desktop", Some("org.freedesktop.portal.Settings"), "ReadOne", &("org.freedesktop.appearance", "color-scheme"))
            .ok()?;
        let v: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
        u32::try_from(&v).ok()
    }

    #[derive(Default)]
    pub struct Top {
        applied: Option<bool>,
        answer: Arc<Mutex<Option<Outcome>>>,
    }

    impl Top {
        /// Asks the helper whenever Keep on Top changes (and once at start), and shows what the user needs to know
        /// about a change they made.
        pub fn follow(&mut self, state: &mut AppState, ctx: &egui::Context) {
            let on = state.settings.keep_on_top;
            if self.applied != Some(on) {
                let chosen_now = self.applied.is_some();
                self.applied = Some(on);
                let (answer, ctx) = (self.answer.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let outcome = apply(on);
                    if chosen_now {
                        *answer.lock().unwrap() = Some(outcome);
                        ctx.request_repaint();
                    }
                });
            }
            if state.dialog == Dialog::None {
                if let Some((title, text)) = self.answer.lock().unwrap().take().as_ref().and_then(message) {
                    state.dialog = Dialog::Message(title, text);
                }
            }
        }
    }
}
