use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Shape, Ui, pos2, vec2};

use crate::ui::icons::{Icon, paint_icon};
use crate::ui::kit::{ACCENT, BAR, PANEL};

pub const HEADER: f32 = 24.0;
pub const TABS: f32 = 44.0;

const NAME: f32 = 13.0;
const TAB_NAME: f32 = 11.0;
const ARROW: f32 = 4.0;

pub fn header(ui: &mut Ui, name: &str, is_open: &mut bool) {
    let rect = bar(ui);
    let response = ui.interact(rect, ui.scope_id().with(name), Sense::click());
    let color = ui.style().interact(&response).text_color();
    let at = rect.left_center() + vec2(8.0, 0.0);
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(NAME),
        color,
    );
    arrow(ui, rect, *is_open, color);
    if response.on_hover_text(hint(*is_open)).clicked() {
        *is_open = !*is_open;
    }
}

pub fn tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    names: &[(T, Icon, &str)],
    current: &mut T,
    is_open: &mut bool,
) {
    let size = vec2(ui.available_width(), TABS);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BAR);
    let width = rect.width() / names.len() as f32;
    for (index, (tab, icon, name)) in names.iter().enumerate() {
        let corner = pos2(rect.left() + width * index as f32, rect.top());
        let area = Rect::from_min_size(corner, vec2(width, TABS));
        let is_current = *is_open && tab == current;
        let response = ui.interact(area, ui.scope_id().with(name), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tab, true, *name));
        let color = match (is_current, response.hovered()) {
            (true, _) => Color32::WHITE,
            (false, true) => Color32::from_gray(210),
            (false, false) => Color32::from_gray(150),
        };
        if is_current {
            let round = egui::CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            };
            ui.painter()
                .rect_filled(area.shrink2(vec2(1.0, 0.0)), round, PANEL);
            let line = Rect::from_center_size(
                pos2(area.center().x, area.top() + 1.5),
                vec2(width * 0.5, 3.0),
            );
            ui.painter().rect_filled(line, 1.5, ACCENT);
        }
        let middle = pos2(area.center().x, area.top() + 17.0);
        paint_icon(ui.painter(), middle, *icon, color);
        ui.painter().text(
            pos2(area.center().x, area.bottom() - 10.0),
            Align2::CENTER_CENTER,
            *name,
            FontId::proportional(TAB_NAME),
            color,
        );
        let hint = if is_current {
            "Clique para recolher"
        } else {
            name
        };
        if response.on_hover_text(hint).clicked() {
            *is_open = !is_current;
            *current = *tab;
        }
    }
}

#[cfg(test)]
pub fn widest_tab(ui: &Ui, names: &[&str]) -> f32 {
    let width = |name: &&str| {
        let font = FontId::proportional(TAB_NAME);
        let text = (*name).to_owned();
        let text = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
        text.size().x
    };
    names.iter().map(width).fold(0.0, f32::max)
}

fn bar(ui: &mut Ui) -> Rect {
    let size = vec2(ui.available_width(), HEADER);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BAR);
    rect
}

fn hint(is_open: bool) -> &'static str {
    if is_open { "Recolher" } else { "Abrir" }
}

fn arrow(ui: &Ui, bar: Rect, is_open: bool, color: Color32) {
    let center = bar.right_center() - vec2(12.0, 0.0);
    let points = if is_open {
        [vec2(-ARROW, -2.0), vec2(ARROW, -2.0), vec2(0.0, 3.0)]
    } else {
        [vec2(2.0, -ARROW), vec2(2.0, ARROW), vec2(-3.0, 0.0)]
    };
    let points = points.map(|point| center + point).to_vec();
    ui.painter()
        .add(Shape::convex_polygon(points, color, egui::Stroke::NONE));
}
