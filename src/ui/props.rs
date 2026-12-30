use eframe::egui::{self, DragValue, Popup};
use glam::{Quat, Vec3};

use crate::core::camera::OrbitCamera;
use crate::core::prop::{FARTHEST, LEAST_SIZE, MOST_SIZE, Prop, Shape};
use crate::core::prop_gesture::resized;
use crate::core::skeleton::Bone;
use crate::shapes::Model;
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::kit::{actions, choices, section, switch};

const MENU_ROW: f32 = 24.0;
const MENU_WIDTH: f32 = 120.0;
const SIDES: [&str; 3] = ["Largura", "Altura", "Profund."];
const PLACES: [(&str, &str); 3] = [
    ("Lado", "Positivo: esquerda do manequim"),
    ("Altura", "Do chão até a base do objeto"),
    ("Frente", "Positivo: para a frente do manequim"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Rest,
    Attach(Bone),
    AttachBoth,
    Fit,
    Release,
}

pub fn detail(prop: &Prop, figures: usize) -> String {
    let Some(hold) = prop.hold else {
        return measures(prop);
    };
    let hand = if hold.hand.is_right() { "D" } else { "E" };
    if hold.other.is_some() {
        return match figures {
            1 => "nas duas mãos".to_owned(),
            _ => format!("duas mãos do {}", hold.figure + 1),
        };
    }
    if figures > 1 {
        format!("mão {hand} do {}", hold.figure + 1)
    } else {
        format!("na mão {hand}")
    }
}

pub fn measures(prop: &Prop) -> String {
    let [x, y, z] = (prop.size * 100.0).to_array();
    format!("{x:.0} × {y:.0} × {z:.0} cm")
}

pub fn shape_menu(button: &egui::Response) -> Option<Shape> {
    let menu = Popup::menu(button).show(|ui| {
        ui.set_width(MENU_WIDTH);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut chosen = None;
        for shape in Shape::ALL {
            let size = egui::vec2(MENU_WIDTH, MENU_ROW);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), shape.name())
            });
            let style = ui.style().interact(&response);
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, style.corner_radius, style.weak_bg_fill);
            }
            let color = style.text_color();
            let left = rect.left_center();
            let center = left + egui::vec2(14.0, 0.0);
            paint_icon(ui.painter(), center, Icon::Prop(shape), color);
            ui.painter().text(
                left + egui::vec2(30.0, 0.0),
                egui::Align2::LEFT_CENTER,
                shape.name(),
                egui::FontId::proportional(13.0),
                color,
            );
            if response.clicked() {
                chosen = Some(shape);
            }
        }
        chosen
    });
    menu.and_then(|menu| menu.inner)
}

pub fn prop_controls(
    ui: &mut egui::Ui,
    prop: &mut Prop,
    model: &Model,
    keep_ratio: &mut bool,
    camera: &OrbitCamera,
    holder: Option<usize>,
) -> Option<Change> {
    let mut change = None;
    section(ui, "Prender à mão", |ui| {
        change = hold_controls(ui, prop, holder);
    });
    section(ui, "Medidas (cm)", |ui| {
        size_controls(ui, prop, model, *keep_ratio);
        let hint = "Mudar um lado muda os outros junto; vale também para os quadrados";
        switch(ui, "Manter proporção", hint, keep_ratio);
    });
    section(ui, "Posição (cm)", |ui| {
        let base = model.lowest(prop);
        let mut place = prop.position.with_y(base);
        row_of_values(ui, PLACES.map(|(name, _)| name), |ui, axis| {
            let value = centimeters(ui, &mut place[axis], -FARTHEST..=FARTHEST);
            value.on_hover_text(PLACES[axis].1);
        });
        let moved = place - prop.position.with_y(base);
        if moved != Vec3::ZERO {
            prop.position += moved;
        }
        let hint = "Sobe ou desce até encostar no chão";
        if actions(ui, 1, &[("Apoiar no chão", hint)]).is_some() {
            change = Some(Change::Rest);
        }
    });
    section(ui, "Giro", |ui| turn_controls(ui, prop, camera));
    section(ui, "Cor", |ui| {
        ui.horizontal(|ui| {
            let mut color = prop.color.to_array();
            if ui.color_edit_button_rgb(&mut color).changed() {
                prop.color = Vec3::from_array(color);
            }
            ui.weak("Some em Construção e Silhueta");
        });
    });
    change
}

fn hold_controls(ui: &mut egui::Ui, prop: &Prop, holder: Option<usize>) -> Option<Change> {
    let mut change = None;
    let held = match prop.hold {
        None => Change::Release,
        Some(hold) if hold.other.is_some() => Change::AttachBoth,
        Some(hold) => Change::Attach(hold.hand),
    };
    let hint = "Acompanha a mão; se estiver longe, vem até ela";
    let both = "A outra mão segura também e acompanha; se não alcançar, o objeto vem ao peito";
    let free = "Fica parado quando o braço se move";
    let options = [
        (Change::Release, "Solto", free),
        (Change::Attach(Bone::HandLeft), "Esquerda", hint),
        (Change::Attach(Bone::HandRight), "Direita", hint),
        (Change::AttachBoth, "Duas", both),
    ];
    if let Some(choice) = choices(ui, 4, held, &options) {
        change = Some(choice);
    }
    if prop.hold.is_some() {
        let hint = "Põe na posição padrão: atravessado no punho ou encostado na palma";
        if actions(ui, 1, &[("Encaixar na mão", hint)]).is_some() {
            change = Some(Change::Fit);
        }
    }
    if let Some(figure) = holder {
        ui.weak(format!("Mão do Manequim {}", figure + 1))
            .on_hover_text("Para trocar, solte o objeto e escolha outro manequim na lista");
    }
    change
}

fn size_controls(ui: &mut egui::Ui, prop: &mut Prop, model: &Model, keep_ratio: bool) {
    let mut wanted = None;
    row_of_values(ui, SIDES, |ui, axis| {
        let mut size = prop.size[axis];
        if centimeters(ui, &mut size, LEAST_SIZE..=MOST_SIZE).changed() {
            wanted = Some((axis, size));
        }
    });
    if let Some((axis, value)) = wanted {
        let size = if keep_ratio {
            prop.size * (value / prop.size[axis])
        } else {
            let mut size = prop.size;
            size[axis] = value;
            size
        };
        *prop = resized(prop, size, model.half * 2.0, 1);
    }
}

fn turn_controls(ui: &mut egui::Ui, prop: &mut Prop, camera: &OrbitCamera) {
    let quarter = std::f32::consts::FRAC_PI_2;
    let to_camera = Quat::from_rotation_y(camera.yaw) * Quat::from_rotation_x(-camera.pitch);
    let turns = [
        (
            "Virar 45°",
            "Gira em pé, como um pião",
            Quat::from_rotation_y(quarter / 2.0) * prop.rotation,
        ),
        (
            "Tombar 90°",
            "Deita para a frente",
            Quat::from_rotation_x(quarter) * prop.rotation,
        ),
        ("Endireitar", "Volta a ficar reto", Quat::IDENTITY),
        ("Para a câmera", "Fica de frente para quem olha", to_camera),
    ];
    let names = turns.map(|(name, hint, _)| (name, hint));
    if let Some(index) = actions(ui, 2, &names) {
        prop.rotation = turns[index].2.normalize();
    }
}

fn row_of_values(
    ui: &mut egui::Ui,
    names: [&str; 3],
    mut add_value: impl FnMut(&mut egui::Ui, usize),
) {
    let shown = || (0..3).filter(|axis| !names[*axis].is_empty());
    egui::Grid::new(names)
        .num_columns(3)
        .spacing([10.0, 2.0])
        .show(ui, |ui| {
            for axis in shown() {
                ui.weak(names[axis]);
            }
            ui.end_row();
            for axis in shown() {
                add_value(ui, axis);
            }
            ui.end_row();
        });
}

fn centimeters(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
) -> egui::Response {
    let mut shown = *value * 100.0;
    let field = DragValue::new(&mut shown)
        .range(range.start() * 100.0..=range.end() * 100.0)
        .speed(0.5)
        .max_decimals(1);
    let response = ui.add_sized([72.0, 20.0], field);
    if response.changed() {
        *value = shown / 100.0;
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overflow;

    #[test]
    fn the_controls_fit_in_the_side_panel_and_change_nothing_alone() {
        for shape in Shape::ALL {
            let mut prop = Prop::new(shape);
            prop.size *= 1.234;
            prop.position = Vec3::new(-7.654, 1.0, 9.0);
            let (start, model) = (prop.clone(), Model::new(&prop));
            let camera = OrbitCamera::default();
            let extra = overflow(|ui| {
                prop_controls(ui, &mut prop, &model, &mut false, &camera, Some(7));
            });
            assert!(extra <= 0.5, "{shape:?} passou {extra} pontos");
            assert_eq!(prop, start);
        }
    }

    #[test]
    fn a_prop_turned_to_the_camera_faces_the_eye() {
        let mut camera = OrbitCamera::default();
        (camera.yaw, camera.pitch) = (0.7, 0.4);
        let turn = Quat::from_rotation_y(camera.yaw) * Quat::from_rotation_x(-camera.pitch);
        assert!((turn * Vec3::Z).distance(-camera.forward()) < 1e-4);
        assert!((turn * Vec3::X).distance(camera.sides().0) < 1e-4);
    }
}
