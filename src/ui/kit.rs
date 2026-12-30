use std::ops::RangeInclusive;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, DragValue, FontId, Frame, Margin, Rect, Response, Sense,
    Shape, Slider, Stroke, Ui, pos2, vec2,
};
use glam::Vec3;

use crate::ui::icons::{Icon, paint_icon};

pub const PANEL: Color32 = Color32::from_gray(29);
pub const BAR: Color32 = Color32::from_gray(22);
pub const ACCENT: Color32 = Color32::from_rgb(44, 118, 184);
const CARD: Color32 = Color32::from_gray(38);
const CELL: Color32 = Color32::from_gray(54);
const TITLE: f32 = 24.0;
const ROW: f32 = 22.0;
const LABEL: f32 = 78.0;
const VALUE: f32 = 60.0;
const GAP: f32 = 4.0;
const ARROW: f32 = 3.5;

pub fn dress(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|style| {
        style.interaction.selectable_labels = false;
        style.spacing.item_spacing = vec2(6.0, 5.0);
        style.spacing.interact_size.y = 20.0;
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke.color = Color32::WHITE;
        visuals.slider_trailing_fill = true;
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_gray(185);
        visuals.widgets.inactive.weak_bg_fill = CELL;
        visuals.widgets.inactive.bg_fill = Color32::from_gray(66);
        visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(70);
        for widget in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = CornerRadius::same(5);
        }
    });
}

pub struct Card<'a> {
    name: &'a str,
    starts_open: bool,
    reset: Option<&'a str>,
}

impl<'a> Card<'a> {
    pub fn new(name: &'a str) -> Self {
        Self {
            name,
            starts_open: true,
            reset: None,
        }
    }

    pub fn closed(mut self) -> Self {
        self.starts_open = false;
        self
    }

    pub fn reset(mut self, hint: &'a str, is_changed: bool) -> Self {
        self.reset = is_changed.then_some(hint);
        self
    }

    pub fn show(self, ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) -> bool {
        let id = egui::Id::unique("card").with(self.name);
        let is_open = ui.memory(|memory| memory.data.get_temp(id));
        let mut is_open = is_open.unwrap_or(self.starts_open);
        let mut wants_reset = false;
        Frame::NONE.fill(CARD).corner_radius(6).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let size = vec2(ui.available_width(), TITLE);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, is_open, self.name)
            });
            if let Some(hint) = self.reset {
                let area = Rect::from_min_max(pos2(rect.right() - 28.0, rect.top()), rect.max);
                let button = ui.interact(area, id.with("reset"), Sense::click());
                let color = ui.style().interact(&button).text_color();
                paint_icon(ui.painter(), area.center(), Icon::Reset, color);
                wants_reset = button.on_hover_text(hint).clicked();
            }
            let color = match response.hovered() {
                true => Color32::WHITE,
                false => Color32::from_gray(215),
            };
            arrow(ui, rect.left_center() + vec2(12.0, 0.0), is_open);
            ui.painter().text(
                rect.left_center() + vec2(22.0, 0.0),
                Align2::LEFT_CENTER,
                self.name,
                FontId::proportional(13.0),
                color,
            );
            if response.clicked() {
                is_open = !is_open;
                ui.memory_mut(|memory| memory.data.insert_temp(id, is_open));
            }
            if is_open {
                let margin = Margin {
                    left: 9,
                    right: 9,
                    top: 2,
                    bottom: 9,
                };
                Frame::NONE.inner_margin(margin).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.set_width(ui.available_width());
                    add_contents(ui);
                });
            }
        });
        ui.add_space(2.0);
        wants_reset
    }
}

pub fn section(ui: &mut Ui, name: &str, add_contents: impl FnOnce(&mut Ui)) {
    Card::new(name).show(ui, add_contents);
}

fn arrow(ui: &Ui, center: egui::Pos2, is_open: bool) {
    let points = match is_open {
        true => [vec2(-ARROW, -1.5), vec2(ARROW, -1.5), vec2(0.0, 2.5)],
        false => [vec2(-1.5, -ARROW), vec2(-1.5, ARROW), vec2(2.5, 0.0)],
    };
    let points = points.map(|point| center + point).to_vec();
    let color = Color32::from_gray(140);
    ui.painter()
        .add(Shape::convex_polygon(points, color, Stroke::NONE));
}

pub struct Scale {
    pub times: f32,
    pub suffix: &'static str,
    pub decimals: usize,
    pub logarithmic: bool,
}

pub const PERCENT: Scale = Scale {
    times: 100.0,
    suffix: "%",
    decimals: 0,
    logarithmic: false,
};
pub const DEGREES: Scale = Scale {
    times: 180.0 / std::f32::consts::PI,
    suffix: "°",
    decimals: 0,
    logarithmic: false,
};
pub const CENTIMETERS: Scale = Scale {
    times: 100.0,
    suffix: " cm",
    decimals: 0,
    logarithmic: false,
};
pub const TIMES: Scale = Scale {
    times: 1.0,
    suffix: "×",
    decimals: 1,
    logarithmic: true,
};

pub fn slider(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    scale: &Scale,
) -> Response {
    let mut shown = *value * scale.times;
    let limits = range.start() * scale.times..=range.end() * scale.times;
    let response = ui.horizontal(|ui| {
        label(ui, name).on_hover_text(hint);
        let spacing = ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = ui.available_width() - VALUE - spacing;
        let slider = Slider::new(&mut shown, limits.clone())
            .logarithmic(scale.logarithmic)
            .show_value(false);
        let bar = ui.add(slider).on_hover_text(hint);
        let field = DragValue::new(&mut shown)
            .range(limits)
            .speed(1.0 / 10f32.powi(scale.decimals as i32))
            .suffix(scale.suffix)
            .fixed_decimals(scale.decimals);
        bar.union(ui.add_sized([VALUE, 18.0], field))
    });
    if response.inner.changed() {
        *value = shown / scale.times;
    }
    response.inner
}

pub fn label(ui: &mut Ui, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(LABEL, ROW), Sense::hover());
    let color = ui.visuals().text_color();
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        color,
    );
    response
}

pub fn switch(ui: &mut Ui, name: &str, hint: &str, is_on: &mut bool) -> Response {
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    flip(ui, rect, &response, name, is_on);
    response.on_hover_text(hint)
}

fn flip(ui: &Ui, rect: Rect, response: &Response, name: &str, is_on: &mut bool) {
    if response.clicked() {
        *is_on = !*is_on;
    }
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, *is_on, name));
    let color = match response.hovered() {
        true => Color32::WHITE,
        false => ui.visuals().text_color(),
    };
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(12.5),
        color,
    );
    let pill = Rect::from_center_size(rect.right_center() - vec2(14.0, 0.0), vec2(28.0, 15.0));
    let share = ui.ctx().animate_bool_responsive(response.id, *is_on);
    let fill = Color32::from_gray(74).lerp_to_gamma(ACCENT, share);
    ui.painter().rect_filled(pill, 7.5, fill);
    let knob = egui::lerp(pill.left() + 7.5..=pill.right() - 7.5, share);
    let knob = pos2(knob, pill.center().y);
    ui.painter()
        .circle_filled(knob, 5.5, Color32::from_gray(235));
}

pub fn ink(ui: &mut Ui, name: &str, hint: &str, ink: &mut Vec3, is_shown: Option<&mut bool>) {
    ui.horizontal(|ui| {
        let mut color = ink.to_array();
        if ui.color_edit_button_rgb(&mut color).changed() {
            *ink = Vec3::from_array(color);
        }
        match is_shown {
            Some(is_shown) => {
                switch(ui, name, hint, is_shown);
            }
            None => {
                label(ui, name).on_hover_text(hint);
            }
        }
    });
}

pub fn choices<T: Copy + PartialEq>(
    ui: &mut Ui,
    columns: usize,
    current: T,
    options: &[(T, &str, &str)],
) -> Option<T> {
    let cells = options
        .iter()
        .map(|(value, name, hint)| (*name, *hint, Some(*value == current)));
    let chosen = cells_of(ui, columns, cells)?;
    let chosen = options[chosen].0;
    (chosen != current).then_some(chosen)
}

pub fn actions(ui: &mut Ui, columns: usize, options: &[(&str, &str)]) -> Option<usize> {
    let cells = options.iter().map(|(name, hint)| (*name, *hint, None));
    cells_of(ui, columns, cells)
}

fn cells_of<'a>(
    ui: &mut Ui,
    columns: usize,
    cells: impl ExactSizeIterator<Item = (&'a str, &'a str, Option<bool>)>,
) -> Option<usize> {
    let width = ui.available_width();
    let rows = cells.len().div_ceil(columns);
    let height = rows as f32 * (ROW + GAP) - GAP;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let each = (width - GAP * (columns - 1) as f32) / columns as f32;
    let mut chosen = None;
    for (index, (name, hint, state)) in cells.enumerate() {
        let (row, column) = (index / columns, index % columns);
        let corner = vec2(column as f32 * (each + GAP), row as f32 * (ROW + GAP));
        let rect = Rect::from_min_size(area.min + corner, vec2(each, ROW));
        let id = ui.scope_id().with((name, columns, "cell"));
        let response = ui.interact(rect, id, Sense::click());
        let is_on = state == Some(true);
        let enabled = ui.is_enabled();
        response.widget_info(|| match state {
            Some(is_on) => {
                egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, is_on, name)
            }
            None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, name),
        });
        let (fill, color) = match (is_on, response.hovered()) {
            (true, _) => (ACCENT, Color32::WHITE),
            (false, true) => (Color32::from_gray(70), Color32::WHITE),
            (false, false) => (CELL, Color32::from_gray(200)),
        };
        ui.painter().rect_filled(rect, 5.0, fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(12.0),
            color,
        );
        if response.on_hover_text(hint).clicked() {
            chosen = Some(index);
        }
    }
    chosen
}

#[cfg(test)]
pub fn widest_name(ui: &Ui, names: &[&str]) -> f32 {
    let width = |name: &&str| {
        let font = FontId::proportional(12.0);
        let text = (*name).to_owned();
        let text = ui.painter().layout_no_wrap(text, font, Color32::WHITE);
        text.size().x
    };
    names.iter().map(width).fold(0.0, f32::max)
}
