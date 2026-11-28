//! The window as a program: the size, title and icon of the native window, then the app inside it.

use crate::{ui::AppState, APP_NAME};

struct Window(AppState);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.draw(ui);
    }
}

/// Opens the window and returns when it closes (exits with 1 if it can't open).
pub fn run() {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP_NAME)
        .with_app_id("org.gallerysyncher.app")
        .with_inner_size([1000.0, 640.0])
        .with_min_inner_size([crate::ui::MIN_WIDTH, crate::ui::MIN_HEIGHT]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(crate::ICON_PNG) {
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
