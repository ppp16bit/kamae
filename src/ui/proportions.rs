use eframe::egui;

use crate::core::proportions::{MAX_SCALE, MIN_SCALE, Proportions};
use crate::ui::kit::Card;

const REGIONS: [(&str, [&str; 2]); 8] = [
    ("Cabeça", ["Altura", "Largura"]),
    ("Tronco", ["Altura", "Largura"]),
    ("Ombros", ["Volume", "Distância entre os ombros"]),
    ("Quadril", ["Altura", "Largura"]),
    ("Braços", ["Comprimento", "Grossura"]),
    ("Mãos", ["Comprimento", "Largura"]),
    ("Pernas", ["Comprimento", "Grossura"]),
    ("Pés", ["Comprimento", "Largura"]),
];
const NAME: f32 = 58.0;

pub fn proportion_controls(ui: &mut egui::Ui, proportions: &mut Proportions, heads: f32) {
    let is_changed = *proportions != Proportions::default();
    let card = Card::new("Proporções").reset("Volta às medidas padrão", is_changed);
    let reset = card.closed().show(ui, |ui| {
        let heads = format!("{heads:.1}").replace('.', ",");
        ui.weak(format!("Altura total: {heads} cabeças"))
            .on_hover_text("Medida em pé; um adulto realista tem cerca de 7,5");
        let spacing = 10.0;
        let slider = (ui.available_width() - NAME - 2.0 * spacing) / 2.0;
        egui::Grid::new("proportions")
            .num_columns(3)
            .spacing([spacing, 4.0])
            .show(ui, |ui| {
                ui.spacing_mut().slider_width = slider;
                ui.label("");
                ui.weak("Comprimento");
                ui.weak("Largura");
                ui.end_row();
                for ((name, measures), size) in REGIONS.into_iter().zip(proportions.regions_mut()) {
                    ui.label(name);
                    scale_slider(ui, name, measures[0], &mut size.length);
                    scale_slider(ui, name, measures[1], &mut size.width);
                    ui.end_row();
                }
            });
    });
    if reset {
        *proportions = Proportions::default();
    }
}

fn scale_slider(ui: &mut egui::Ui, region: &str, measure: &str, scale: &mut f32) {
    let slider = egui::Slider::new(scale, MIN_SCALE..=MAX_SCALE)
        .logarithmic(true)
        .show_value(false);
    let response = ui.add(slider);
    if response.double_clicked() {
        *scale = 1.0;
    }
    let text = format!(
        "{region}, {}: {:.0}%",
        measure.to_lowercase(),
        *scale * 100.0
    );
    if response.dragged() {
        response.show_tooltip_text(text);
    } else {
        response.on_hover_text(text + "\nClique duplo volta a 100%");
    }
}
