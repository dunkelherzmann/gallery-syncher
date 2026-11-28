//! With a command, the command line; without one, the window.

use gallery_syncher::{ui::AppState, APP_NAME};

struct Window(AppState);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.draw(ui);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(gallery_syncher::cli::run(args));
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("org.gallerysyncher.app")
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
            Ok(Box::new(Window(state)))
        }),
    );
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
