pub mod camera;
pub mod cast;
pub mod dock;
pub mod export;
pub mod files;
pub mod help;
pub mod icons;
pub mod kit;
pub mod look;
pub mod notes;
pub mod picture;
pub mod poses;
pub mod posing;
pub mod proportions;
pub mod props;
pub mod ring;
pub mod shortcuts;
pub mod sun;
pub mod viewport;
pub mod window;

use eframe::egui;

pub const PANEL_WIDTH: f32 = 284.0;
pub const PADDING: f32 = 6.0;
pub const SCROLL_GUTTER: f32 = 8.0;

pub fn status_line(ui: &mut egui::Ui, status: Option<&Result<String, String>>) {
    match status {
        Some(Err(message)) => {
            let text = egui::RichText::new(message).color(ui.visuals().error_fg_color);
            ui.add(egui::Label::new(text).truncate());
        }
        Some(Ok(message)) => {
            let text = egui::RichText::new(message).weak();
            ui.add(egui::Label::new(text).truncate());
        }
        None => {
            ui.label("");
        }
    }
}

#[cfg(test)]
pub fn overflow(mut add_contents: impl FnMut(&mut egui::Ui)) -> f32 {
    let mut overflow = 0.0;
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::Panel::right("panel")
            .resizable(false)
            .exact_size(PANEL_WIDTH)
            .show(ui, |ui| {
                ui.set_max_width(PANEL_WIDTH - 2.0 * PADDING);
                let available = ui.max_rect().width();
                add_contents(ui);
                overflow = ui.min_rect().width() - available;
            });
    });
    output.textures_delta.clear();
    overflow
}
