//! The window's colours for light and dark, from Herb's Cash Flow's so his apps look alike, with the thin borders
//! of Gallery Syncher's mockups.

use egui::{Color32, CornerRadius, Stroke};

/// The colours the window is drawn with that egui's own style has no place for.
#[derive(Clone, Copy)]
pub struct Palette {
    /// The main area.
    pub content: Color32,
    /// The header row and the footer.
    pub bar: Color32,
    /// A button, and one under the pointer or pressed.
    pub capsule: Color32,
    pub capsule_on: Color32,
    pub secondary: Color32,
    pub separator: Color32,
    pub danger: Color32,
    /// A summary figure's card, the notice line and the list's heading.
    pub card: Color32,
    /// The row under the pointer.
    pub hover: Color32,
}

const fn grey(value: u8) -> Color32 {
    Color32::from_gray(value)
}

pub fn palette(dark: bool) -> Palette {
    #[cfg(target_os = "linux")]
    return gnome(dark);
    #[cfg(windows)]
    return explorer(dark);
    #[allow(unreachable_code)]
    if dark {
        Palette { content: grey(0x1e), bar: grey(0x1e), capsule: grey(0x38), capsule_on: grey(0x4c), secondary: grey(0x9a), separator: grey(0x39), danger: Color32::from_rgb(0xff, 0x42, 0x45), card: grey(0x26), hover: grey(0x30) }
    } else {
        Palette { content: grey(0xff), bar: grey(0xff), capsule: grey(0xec), capsule_on: grey(0xdc), secondary: grey(0x80), separator: grey(0xe6), danger: Color32::from_rgb(0xff, 0x38, 0x3c), card: grey(0xf4), hover: grey(0xec) }
    }
}

/// GNOME's colours on Linux, sampled from GNOME Files on the Linux machine (`design/linux-ref/nautilus-*.png`):
/// libadwaita's view, sidebar and button greys with Ubuntu's blue accent.
#[cfg(target_os = "linux")]
fn gnome(dark: bool) -> Palette {
    let rgb = Color32::from_rgb;
    if dark {
        Palette { content: rgb(0x1d, 0x1d, 0x20), bar: rgb(0x1d, 0x1d, 0x20), capsule: rgb(0x33, 0x33, 0x36), capsule_on: rgb(0x3e, 0x3e, 0x42), secondary: rgb(0x9f, 0x9f, 0xa1), separator: rgb(0x48, 0x48, 0x4c), danger: rgb(0xff, 0x93, 0x8c), card: rgb(0x26, 0x26, 0x29), hover: rgb(0x2e, 0x2e, 0x32) }
    } else {
        Palette { content: grey(0xff), bar: grey(0xff), capsule: grey(0xec), capsule_on: grey(0xdf), secondary: rgb(0x80, 0x80, 0x84), separator: rgb(0xdb, 0xdb, 0xdc), danger: rgb(0xc0, 0x1c, 0x28), card: grey(0xf7), hover: rgb(0xf0, 0xf0, 0xf1) }
    }
}

/// File Explorer's own colours on Windows, read from pictures of it on Windows 11 in each mode (2026-11-28): the
/// content #191919 / white, the status bar #1c1c1c, the selected row #333333 / #d9d9d9, the pane line #2b2b2b; the
/// red is Windows' own "critical" colour. Only colours change; the shapes stay the Mac's.
#[cfg(windows)]
fn explorer(dark: bool) -> Palette {
    if dark {
        Palette { content: grey(0x19), bar: grey(0x19), capsule: grey(0x2d), capsule_on: grey(0x38), secondary: grey(0x9d), separator: grey(0x2b), danger: Color32::from_rgb(0xff, 0x99, 0xa4), card: grey(0x20), hover: grey(0x33) }
    } else {
        Palette { content: grey(0xff), bar: grey(0xff), capsule: grey(0xf6), capsule_on: grey(0xe5), secondary: grey(0x76), separator: grey(0xe5), danger: Color32::from_rgb(0xc4, 0x2b, 0x1c), card: grey(0xf7), hover: grey(0xd9) }
    }
}

/// The colours of egui's own parts (text, sheets, fields, links, selection) for each system.
struct Base {
    label: Color32,
    sheet: Color32,
    field: Color32,
    stripe: Color32,
    link: Color32,
    selection: Color32,
    border: Color32,
}

fn base(dark: bool) -> Base {
    #[cfg(target_os = "linux")]
    return if dark {
        Base { label: grey(0xff), sheet: Color32::from_rgb(0x36, 0x36, 0x3a), field: Color32::from_rgb(0x2a, 0x2a, 0x2d), stripe: Color32::from_rgb(0x22, 0x22, 0x25), link: Color32::from_rgb(0x78, 0xae, 0xed), selection: Color32::from_rgb(0x00, 0x73, 0xe5), border: Color32::from_rgb(0x44, 0x44, 0x48) }
    } else {
        Base { label: Color32::from_rgb(0x2f, 0x2f, 0x34), sheet: grey(0xff), field: grey(0xff), stripe: grey(0xf7), link: Color32::from_rgb(0x00, 0x62, 0xc4), selection: Color32::from_rgb(0x00, 0x73, 0xe5), border: Color32::from_rgb(0xd4, 0xd4, 0xd6) }
    };
    #[cfg(windows)]
    return if dark {
        Base { label: grey(0xff), sheet: grey(0x20), field: grey(0x2d), stripe: grey(0x1d), link: Color32::from_rgb(0x99, 0xeb, 0xff), selection: Color32::from_rgb(0x00, 0x5f, 0xb8), border: grey(0x3c) }
    } else {
        Base { label: grey(0x1a), sheet: grey(0xf9), field: grey(0xff), stripe: grey(0xfa), link: Color32::from_rgb(0x00, 0x3e, 0x92), selection: Color32::from_rgb(0x00, 0x67, 0xc0), border: grey(0xd1) }
    };
    #[allow(unreachable_code)]
    if dark {
        // The system's second row colour: 5% white on dark.
        Base { label: grey(0xdd), sheet: grey(0x2a), field: grey(0x30), stripe: grey(0x29), link: Color32::from_rgb(0x41, 0x9c, 0xff), selection: Color32::from_rgb(0x00, 0x59, 0xd1), border: grey(0x44) }
    } else {
        // The system's second row colour: #f4f5f5 on light.
        Base { label: grey(0x26), sheet: grey(0xf6), field: grey(0xff), stripe: Color32::from_rgb(0xf4, 0xf5, 0xf5), link: Color32::from_rgb(0x00, 0x68, 0xda), selection: Color32::from_rgb(0x00, 0x64, 0xe1), border: grey(0xd6) }
    }
}

/// The palette for the appearance this part of the window is drawn in.
pub fn of(ui: &egui::Ui) -> Palette {
    palette(ui.visuals().dark_mode)
}

fn visuals(dark: bool) -> egui::Visuals {
    let p = palette(dark);
    let b = base(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    let label = b.label;
    let radius = CornerRadius::same(6);
    v.panel_fill = p.content;
    v.window_fill = b.sheet;
    v.extreme_bg_color = p.content;
    v.text_edit_bg_color = Some(b.field);
    v.faint_bg_color = b.stripe;
    v.weak_text_color = Some(p.secondary);
    v.hyperlink_color = b.link;
    v.selection.bg_fill = b.selection;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0, p.separator);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.separator);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, label);
    for (widget, fill) in [(&mut v.widgets.inactive, p.capsule), (&mut v.widgets.hovered, p.capsule_on), (&mut v.widgets.active, p.capsule_on), (&mut v.widgets.open, p.capsule_on)] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        // A thin border on buttons, pickers and fields, as in the approved mockups.
        widget.bg_stroke = Stroke::new(1.0, b.border);
        widget.fg_stroke = Stroke::new(1.0, label);
        widget.corner_radius = radius;
        widget.expansion = 0.0;
    }
    v.widgets.noninteractive.corner_radius = radius;
    v
}

/// The semibold face: titles, the server's name, the chosen filter, column headings, default buttons.
pub fn bold_family() -> egui::FontFamily {
    egui::FontFamily::Name("bold".into())
}

pub fn bold(size: f32) -> egui::FontId {
    egui::FontId::new(size, bold_family())
}

/// Pickers drawn like fields: the content colour with a border, not a button's grey.
pub fn field_look(ui: &mut egui::Ui) {
    let p = of(ui);
    let widgets = &mut ui.visuals_mut().widgets;
    widgets.inactive.weak_bg_fill = p.content;
    widgets.hovered.weak_bg_fill = p.content;
}

/// Gives the window its fonts, sizes, spacing and both sets of colours.
pub fn install(ctx: &egui::Context) {
    // The Mac's own font on the Mac; elsewhere Inter, which is close to it and travels inside the app,
    // so the three versions look alike whatever fonts a machine has. The variable face, so the
    // semibold below is a real weight there too.
    #[cfg(target_os = "macos")]
    let font = std::fs::read("/System/Library/Fonts/SFNS.ttf").ok();
    #[cfg(not(target_os = "macos"))]
    let font = Some(include_bytes!("../assets/Inter-Variable.ttf").to_vec());
    let mut fonts = egui::FontDefinitions::default();
    if let Some(bytes) = font {
        fonts.font_data.insert("system".into(), egui::FontData::from_owned(bytes.clone()).into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "system".into());
        // The same face at semibold for titles, names and default buttons: SF and Inter are variable fonts, so the
        // weight is set rather than read from a second file.
        let tweak = egui::FontTweak { coords: egui::epaint::text::VariationCoords::new([(b"wght", 600.0)]), ..Default::default() };
        fonts.font_data.insert("system-bold".into(), egui::FontData::from_owned(bytes).tweak(tweak).into());
    }
    // The Mac's menu signs (↩ for Return) live in Apple Symbols, after the main font.
    #[cfg(target_os = "macos")]
    if let Ok(symbols) = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf") {
        fonts.font_data.insert("symbols".into(), egui::FontData::from_owned(symbols).into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().push("symbols".into());
    }
    let mut bold: Vec<String> = fonts.font_data.contains_key("system-bold").then(|| "system-bold".to_string()).into_iter().collect();
    bold.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
    fonts.families.insert(bold_family(), bold);
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
    ctx.set_visuals_of(egui::Theme::Light, visuals(false));
    ctx.all_styles_mut(|style| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        style.text_styles.insert(TextStyle::Body, FontId::new(13.5, Proportional));
        style.text_styles.insert(TextStyle::Button, FontId::new(13.5, Proportional));
        style.text_styles.insert(TextStyle::Small, FontId::new(11.0, Proportional));
        style.text_styles.insert(TextStyle::Heading, FontId::new(17.0, bold_family()));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.interact_size.y = 26.0;
    });
}
