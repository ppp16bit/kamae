use eframe::egui::{
    self, Area, Color32, CursorIcon, Id, Order, PointerButton, Pos2, Rect, ResizeDirection, Sense,
    Vec2, ViewportCommand, pos2, vec2,
};

use crate::ui::icons::{BUTTON, Icon, paint_icon};

pub const CONTROLS: Vec2 = vec2(3.0 * BUTTON.x, BUTTON.y);
pub const MARGIN: Vec2 = vec2(8.0, 6.0);
const EDGE: f32 = 5.0;
const CORNER: f32 = 12.0;
const QUIET: f32 = 0.65;

pub fn drag_area(ui: &mut egui::Ui, rect: Rect) {
    let response = ui.interact(rect, Id::unique("window_drag"), Sense::click_and_drag());
    if response.drag_started_by(PointerButton::Primary) {
        ui.send_viewport_cmd(ViewportCommand::StartDrag);
    } else if response.double_clicked() {
        ui.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized(ui.ctx())));
    }
}

pub fn controls(ctx: &egui::Context, ink: Color32) {
    let maximized = is_maximized(ctx);
    let (icon, name) = match maximized {
        true => (Icon::Restore, "Restaurar"),
        false => (Icon::Maximize, "Maximizar"),
    };
    let buttons = [
        (Icon::Lower, "Minimizar", ViewportCommand::Minimized(true)),
        (icon, name, ViewportCommand::Maximized(!maximized)),
        (Icon::Close, "Fechar", ViewportCommand::Close),
    ];
    let corner = ctx.viewport_rect().right_top();
    let place = corner + vec2(-MARGIN.x - CONTROLS.x, MARGIN.y);
    overlay(
        ctx,
        "window_controls",
        Rect::from_min_size(place, CONTROLS),
        |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for (icon, name, command) in buttons {
                    let (rect, response) = ui.allocate_exact_size(BUTTON, Sense::click_and_drag());
                    response
                        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    let strength = if response.hovered() { 1.0 } else { QUIET };
                    let ink = ink.gamma_multiply(strength);
                    paint_icon(ui.painter(), rect.center(), icon, ink);
                    if response.drag_started_by(PointerButton::Primary) {
                        ui.send_viewport_cmd(ViewportCommand::StartDrag);
                    } else if response.on_hover_text(name).clicked() {
                        ui.send_viewport_cmd(command);
                    }
                }
            });
        },
    );
}

pub fn edges(ctx: &egui::Context) {
    let is_filled = ctx.input(|input| {
        let window = input.viewport();
        window.maximized == Some(true) || window.fullscreen == Some(true)
    });
    if is_filled {
        return;
    }
    for (index, (direction, cursor, rect)) in handles(ctx.viewport_rect()).into_iter().enumerate() {
        overlay(ctx, ("window_edge", index), rect, |ui| {
            let (_, response) = ui.allocate_exact_size(rect.size(), Sense::drag());
            if response.hovered() {
                ui.set_cursor_icon(cursor);
            }
            let is_pressed = ui.input(|input| input.pointer.primary_pressed());
            if response.is_pointer_button_down_on() && is_pressed {
                ui.send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        });
    }
}

fn handles(window: Rect) -> [(ResizeDirection, CursorIcon, Rect); 8] {
    use ResizeDirection::*;
    let (low, high) = (window.min, window.max);
    let between = |from: Pos2, to: Pos2| Rect::from_min_max(from, to);
    let corner = Vec2::splat(CORNER);
    [
        (
            North,
            CursorIcon::ResizeNorth,
            between(pos2(low.x + EDGE, low.y), pos2(high.x - EDGE, low.y + EDGE)),
        ),
        (
            South,
            CursorIcon::ResizeSouth,
            between(
                pos2(low.x + CORNER, high.y - EDGE),
                pos2(high.x - CORNER, high.y),
            ),
        ),
        (
            West,
            CursorIcon::ResizeWest,
            between(
                pos2(low.x, low.y + EDGE),
                pos2(low.x + EDGE, high.y - CORNER),
            ),
        ),
        (
            East,
            CursorIcon::ResizeEast,
            between(
                pos2(high.x - EDGE, low.y + EDGE),
                pos2(high.x, high.y - CORNER),
            ),
        ),
        (
            NorthWest,
            CursorIcon::ResizeNorthWest,
            Rect::from_min_size(low, Vec2::splat(EDGE)),
        ),
        (
            NorthEast,
            CursorIcon::ResizeNorthEast,
            Rect::from_min_size(pos2(high.x - EDGE, low.y), Vec2::splat(EDGE)),
        ),
        (
            SouthWest,
            CursorIcon::ResizeSouthWest,
            Rect::from_min_size(pos2(low.x, high.y - CORNER), corner),
        ),
        (
            SouthEast,
            CursorIcon::ResizeSouthEast,
            Rect::from_min_size(high - corner, corner),
        ),
    ]
}

fn overlay(
    ctx: &egui::Context,
    name: impl std::hash::Hash + std::fmt::Debug,
    rect: Rect,
    contents: impl FnOnce(&mut egui::Ui),
) {
    Area::new(Id::unique(name))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ctx, contents);
}

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Vec2 = vec2(800.0, 600.0);

    fn commands(maximized: bool, clicks: &[Pos2]) -> Vec<ViewportCommand> {
        let ctx = egui::Context::default();
        let mut sent = Vec::new();
        let mut frame = |events: Vec<egui::Event>| {
            let mut input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, WINDOW)),
                events,
                ..Default::default()
            };
            let window = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            window.maximized = Some(maximized);
            let mut output = ctx.run_ui(input, |ui| {
                drag_area(ui, Rect::from_min_size(Pos2::ZERO, vec2(WINDOW.x, 36.0)));
                controls(ui.ctx(), Color32::WHITE);
                edges(ui.ctx());
            });
            output.textures_delta.clear();
            for window in output.viewport_output.into_values() {
                let all = window.commands.into_iter();
                sent.extend(all.filter(|sent| !matches!(sent, ViewportCommand::SetTheme(_))));
            }
        };
        frame(Vec::new());
        frame(Vec::new());
        for pos in clicks {
            frame(vec![egui::Event::PointerMoved(*pos)]);
            for pressed in [true, false] {
                frame(vec![egui::Event::PointerButton {
                    pos: *pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
        }
        frame(Vec::new());
        sent
    }

    fn button(index: usize) -> Pos2 {
        let left = WINDOW.x - MARGIN.x - CONTROLS.x;
        pos2(
            left + CONTROLS.x / 6.0 * (2 * index + 1) as f32,
            MARGIN.y + CONTROLS.y / 2.0,
        )
    }

    #[test]
    fn each_button_sends_its_own_command() {
        use ViewportCommand::*;
        assert_eq!(commands(false, &[button(0)]), [Minimized(true)]);
        assert_eq!(commands(false, &[button(1)]), [Maximized(true)]);
        assert_eq!(commands(true, &[button(1)]), [Maximized(false)]);
        assert_eq!(commands(false, &[button(2)]), [Close]);
    }

    #[test]
    fn a_double_click_on_the_bar_fills_the_screen_and_a_single_one_does_nothing() {
        let bar = pos2(300.0, 18.0);
        assert_eq!(commands(false, &[bar]), []);
        let expected = [ViewportCommand::Maximized(true)];
        assert_eq!(commands(false, &[bar, bar]), expected);
    }

    #[test]
    fn every_edge_resizes_its_side_unless_the_window_fills_the_screen() {
        use ResizeDirection::*;
        let (right, bottom) = (WINDOW.x - 2.0, WINDOW.y - 2.0);
        let places = [
            (North, pos2(400.0, 2.0)),
            (South, pos2(400.0, bottom)),
            (West, pos2(2.0, 300.0)),
            (East, pos2(right, 300.0)),
            (NorthWest, pos2(2.0, 2.0)),
            (NorthEast, pos2(right, 2.0)),
            (SouthWest, pos2(2.0, bottom)),
            (SouthEast, pos2(right, bottom)),
        ];
        for (direction, place) in places {
            let expected = [ViewportCommand::BeginResize(direction)];
            assert_eq!(commands(false, &[place]), expected);
            assert_eq!(commands(true, &[place]), []);
        }
    }
}
