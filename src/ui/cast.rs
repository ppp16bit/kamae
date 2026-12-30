use std::rc::Rc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{self, Color32, FontId, Rect, Sense, pos2, vec2};

use crate::core::prop::Shape;
use crate::core::studio::{MOST_FIGURES, Studio};
use crate::mannequin::Body;
use crate::ui::icons::{Icon, icon_button, paint_icon};
use crate::ui::poses::Thumbnail;
use crate::ui::props::{detail, shape_menu};
use crate::ui::shortcuts::Command;

const ROW: f32 = 32.0;
const BUTTONS: f32 = 30.0;
const MOST_ROWS: usize = 4;
const TURN: f32 = 25.0;

fn rows(studio: &Studio) -> usize {
    studio.figures().len() + studio.props().len() + studio.notes().len()
}

pub fn cast_height(studio: &Studio) -> f32 {
    rows(studio).min(MOST_ROWS) as f32 * ROW + BUTTONS
}

pub fn cast_controls(
    ui: &mut egui::Ui,
    bodies: &[Rc<Body>],
    studio: &Studio,
    prop: Option<usize>,
    note: Option<usize>,
) -> Option<Command> {
    let mut command = None;
    let figures = studio.figures();
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("cast")
        .max_height(rows(studio).min(MOST_ROWS) as f32 * ROW)
        .show(ui, |ui| {
            for (index, (body, figure)) in bodies.iter().zip(figures).enumerate() {
                let is_loose = prop.is_none() && note.is_none();
                let is_active = is_loose && index == studio.active_index();
                let name = format!("Manequim {}", index + 1);
                let heads = format!("{:.1} cabeças", body.skeleton.height_in_heads());
                let shown = row(
                    ui,
                    name,
                    heads.replace('.', ","),
                    is_active,
                    |painter, square, color| {
                        let picture = Thumbnail::new(&body.skeleton, &figure.pose, TURN);
                        picture.paint(painter, square.shrink(2.0), color);
                        if let Some(inks) = figure.inks {
                            let [r, g, b] = inks.contour.to_array();
                            let ink = Color32::from(egui::Rgba::from_rgb(r, g, b));
                            let mark = Rect::from_min_size(square.min, vec2(4.0, square.height()));
                            painter.rect_filled(mark, 1.0, ink);
                        }
                    },
                );
                if shown.clicked() {
                    command = Some(Command::Activate(index));
                }
            }
            for (index, object) in studio.props().iter().enumerate() {
                let is_active = prop == Some(index);
                let name = object.title();
                let shown = row(
                    ui,
                    name,
                    detail(object, figures.len()),
                    is_active,
                    |painter, square, color| {
                        paint_icon(painter, square.center(), Icon::Prop(object.shape), color);
                    },
                );
                if shown.clicked() {
                    command = Some(Command::SelectProp(index));
                }
                reveal(ui, &shown, is_active);
            }
            for (index, written) in studio.notes().iter().enumerate() {
                let is_active = note == Some(index);
                let place = if written.pin().is_some() {
                    "nota presa"
                } else {
                    "nota solta"
                };
                let shown = row(
                    ui,
                    written.title(),
                    place.to_owned(),
                    is_active,
                    |painter, square, color| {
                        paint_icon(painter, square.center(), Icon::Note, color);
                    },
                );
                if shown.clicked() {
                    command = Some(Command::SelectNote(index));
                }
                reveal(ui, &shown, is_active);
            }
        });
    let count = figures.len();
    ui.horizontal(|ui| {
        ui.set_height(BUTTONS);
        ui.spacing_mut().item_spacing.x = 2.0;
        let has_copy_room = match (note, prop) {
            (Some(_), _) => studio.has_room_for_notes(),
            (None, Some(_)) => studio.has_room_for_props(),
            (None, None) => count < MOST_FIGURES,
        };
        ui.add_enabled_ui(count < MOST_FIGURES, |ui| {
            let add = icon_button(ui, Icon::Add, "Adicionar manequim");
            if add
                .on_hover_text("Adicionar um manequim em pose neutra")
                .clicked()
            {
                command = Some(Command::Add);
            }
        });
        ui.add_enabled_ui(studio.has_room_for_props(), |ui| {
            let add = icon_button(ui, Icon::Prop(Shape::Box), "Adicionar objeto");
            let add = add.on_hover_text("Adicionar um objeto em forma 3D");
            if let Some(shape) = shape_menu(&add) {
                command = Some(Command::AddProp(shape));
            }
        });
        ui.add_enabled_ui(studio.has_room_for_notes(), |ui| {
            let add = icon_button(ui, Icon::Note, "Adicionar nota");
            if add.on_hover_text("Escrever uma nota na cena (N)").clicked() {
                command = Some(Command::AddNote);
            }
        });
        ui.add_enabled_ui(has_copy_room, |ui| {
            let duplicate = icon_button(ui, Icon::Duplicate, "Duplicar");
            if duplicate
                .on_hover_text("Duplicar o que está escolhido na lista (Ctrl+D)")
                .clicked()
            {
                command = Some(Command::Duplicate);
            }
        });
        let right = egui::Layout::right_to_left(egui::Align::Center);
        ui.with_layout(right, |ui| {
            ui.add_enabled_ui(count > 1 || prop.is_some() || note.is_some(), |ui| {
                let remove = icon_button(ui, Icon::Remove, "Remover");
                if remove
                    .on_hover_text("Remover o que está escolhido na lista (Delete)")
                    .clicked()
                {
                    command = Some(Command::Remove);
                }
            });
        });
    });
    command
}

fn reveal(ui: &egui::Ui, shown: &egui::Response, is_active: bool) {
    if is_active && ui.memory(|memory| memory.data.get_temp(shown.id)) != Some(true) {
        shown.scroll_to_me(None);
    }
    ui.memory_mut(|memory| memory.data.insert_temp(shown.id, is_active));
}

fn row(
    ui: &mut egui::Ui,
    name: String,
    detail: String,
    is_active: bool,
    picture: impl FnOnce(&egui::Painter, Rect, Color32),
) -> egui::Response {
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), is_active, &name)
    });
    let style = ui.style().interact_selectable(&response, is_active);
    if is_active || response.hovered() {
        ui.painter().rect_filled(rect, 0.0, style.weak_bg_fill);
    }
    let color = style.text_color();
    let square = Rect::from_min_size(rect.min + vec2(4.0, 2.0), vec2(28.0, ROW - 4.0));
    ui.painter()
        .rect_filled(square, 2.0, ui.visuals().extreme_bg_color);
    picture(ui.painter(), square, color);
    let font = |size| FontId::proportional(size);
    let faint = color.gamma_multiply(0.7);
    let detail = ui.painter().layout_no_wrap(detail, font(11.0), faint);
    let right = rect.right_center() - vec2(8.0 + detail.size().x, detail.size().y / 2.0);
    let left = rect.left() + 40.0;
    let mut name = LayoutJob::simple_singleline(name, font(13.0), color);
    name.wrap = TextWrapping::truncate_at_width(right.x - left - 8.0);
    let name = ui.painter().layout_job(name);
    let at = pos2(left, rect.center().y - name.size().y / 2.0);
    ui.painter().galley(at, name, color);
    ui.painter().galley(right, detail, faint);
    response
}
