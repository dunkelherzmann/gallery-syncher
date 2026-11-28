//! With a command, the command line; without one, the window.

use gallery_syncher::{ui::AppState, APP_NAME};

struct Window(AppState, #[cfg(target_os = "linux")] linux::Top);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.draw(ui);
        #[cfg(target_os = "linux")]
        self.1.follow(&mut self.0, ui.ctx());
    }
}

/// GNOME on Wayland ignores an app's own request to stay on top: the app's GNOME helper does it (`keep_on_top`).
#[cfg(target_os = "linux")]
mod linux {
    use gallery_syncher::keep_on_top::{apply, message, Outcome};
    use gallery_syncher::ui::{AppState, Dialog};
    use std::sync::{Arc, Mutex};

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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(gallery_syncher::cli::run(args));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("org.gallerysyncher.app") // the GNOME helper finds the window by it (keep_on_top::APP_ID)
        .with_inner_size([1000.0, 640.0])
        .with_min_inner_size([gallery_syncher::ui::MIN_WIDTH, gallery_syncher::ui::MIN_HEIGHT]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(gallery_syncher::ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let result = eframe::run_native(
        APP_NAME,
        options,
        Box::new(|cc| {
            let mut state = AppState::new(&cc.egui_ctx, gs_core::store::DataDir::default_location());
            state.load();
            Ok(Box::new(Window(state, #[cfg(target_os = "linux")] Default::default())))
        }),
    );
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
