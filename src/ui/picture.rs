use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, vec2};

use crate::files::Photo;
use crate::render::{Backdrop, Inset};
use crate::ui::icons::{Icon, paint_icon};
use crate::ui::kit::{ACCENT, Card, PERCENT, actions, choices, slider, switch};

const MARGIN: f32 = 14.0;
const CORNER: f32 = 9.0;
const BUTTON: f32 = 24.0;
const BUTTON_GAP: f32 = 4.0;
const PANELS_CORNER: f32 = 48.0;
const INSET: f32 = 12.0;
const DANGER: Color32 = Color32::from_rgb(190, 60, 55);
const THUMBNAIL: egui::Vec2 = vec2(110.0, 76.0);
const LEAST: f32 = 0.08;
const MOST: f32 = 4.0;
const FULL: Rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Beside,
    Behind,
    Over,
}

const SPOTS: [(Spot, &str, &str); 3] = [
    (Spot::Beside, "Ao lado", "Num canto da tela, para consultar"),
    (
        Spot::Behind,
        "Atrás",
        "No fundo, com o manequim na frente, para copiar a pose",
    ),
    (
        Spot::Over,
        "Por cima",
        "Na frente e transparente, para conferir a pose",
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Open,
    Paste,
}

struct Shown {
    texture: egui::TextureHandle,
    name: String,
    aspect: f32,
    spot: Spot,
    middle: egui::Vec2,
    height: f32,
    opacity: f32,
    is_minimized: bool,
    is_locked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Press {
    Minimize,
    Remove,
}

#[derive(Default)]
pub struct Picture {
    shown: Option<Shown>,
    room: egui::Vec2,
}

impl Shown {
    fn rect(&self, view: Rect) -> Rect {
        let unit = view.height();
        let size = vec2(self.aspect, 1.0) * self.height * unit;
        Rect::from_center_size(view.center() + self.middle * unit, size)
    }

    fn settle(&mut self, spot: Spot, room: egui::Vec2) {
        self.spot = spot;
        let unit = room.y.max(1.0);
        let wide = room.x / unit;
        let whole = (wide / self.aspect).min(1.0);
        self.is_locked = spot != Spot::Beside;
        self.opacity = if spot == Spot::Over { 0.5 } else { 1.0 };
        (self.height, self.middle) = match spot {
            Spot::Beside => {
                let height = (0.3 * wide / self.aspect).min(0.42);
                let half = vec2(height * self.aspect, height) / 2.0;
                let corner = vec2(wide, 1.0) / 2.0 - egui::Vec2::splat(MARGIN / unit);
                (height, half - corner)
            }
            Spot::Behind | Spot::Over => (whole, egui::Vec2::ZERO),
        };
    }

    fn resize(&mut self, factor: f32) {
        self.height = (self.height * factor).clamp(LEAST, MOST);
    }

    fn handle(&mut self, ui: &mut egui::Ui, view: Rect, whole: Rect, seen: Rect) {
        let body = ui.allocate_rect(seen, Sense::click_and_drag());
        let unit = view.height();
        self.middle += body.drag_delta() / unit;
        let mut is_active = body.hovered() || body.dragged();
        if body.hovered() {
            let scroll = ui.input(|input| input.smooth_scroll_delta().y);
            self.resize((scroll * 0.002).exp());
        }
        for (index, corner) in corners(whole).into_iter().enumerate() {
            let area = Rect::from_center_size(corner, egui::Vec2::splat(2.0 * CORNER));
            let handle = ui.interact(area, body.id.with(index), Sense::drag());
            is_active |= handle.hovered() || handle.dragged();
            if handle.dragged()
                && let Some(pointer) = handle.interact_pointer_pos()
            {
                let fixed = whole.center() + (whole.center() - corner);
                let along = corner - fixed;
                let wanted = (pointer - fixed).dot(along);
                let before = self.height;
                self.resize(wanted.max(0.0) / along.length_sq());
                let grown = self.height / before;
                let middle = fixed + along * grown / 2.0;
                self.middle = (middle - view.center()) / unit;
            }
            handle.on_hover_cursor(match index % 2 {
                0 => egui::CursorIcon::ResizeNwSe,
                _ => egui::CursorIcon::ResizeNeSw,
            });
        }
        if is_active {
            let line = Stroke::new(1.5, ACCENT);
            let painter = ui.painter();
            painter.rect_stroke(whole, 0.0, line, StrokeKind::Outside);
            for corner in corners(whole) {
                painter.circle(corner, 4.5, Color32::WHITE, line);
            }
        }
        body.on_hover_cursor(egui::CursorIcon::Move);
    }

    fn tint(&self) -> Color32 {
        Color32::WHITE.gamma_multiply(self.opacity)
    }
}

impl Picture {
    pub fn put(&mut self, ctx: &egui::Context, photo: Photo) {
        let [width, height] = photo.size;
        let image = egui::ColorImage::from_rgba_unmultiplied(photo.size, &photo.pixels);
        let options = egui::TextureOptions::LINEAR;
        let (spot, room) = (self.shown.as_ref().map(|shown| shown.spot), self.room);
        let mut shown = Shown {
            texture: ctx.load_texture("reference", image, options),
            name: photo.name,
            aspect: width as f32 / height.max(1) as f32,
            spot: Spot::Beside,
            middle: egui::Vec2::ZERO,
            height: 1.0,
            opacity: 1.0,
            is_minimized: false,
            is_locked: false,
        };
        shown.settle(spot.unwrap_or(Spot::Beside), room);
        self.shown = Some(shown);
    }

    fn at(&self, wanted: impl Fn(Spot) -> bool) -> Option<&Shown> {
        let shown = self.shown.as_ref()?;
        (!shown.is_minimized && wanted(shown.spot)).then_some(shown)
    }

    pub fn is_behind(&self) -> bool {
        self.at(|spot| spot == Spot::Behind).is_some()
    }

    pub fn paint_behind(
        &self,
        painter: &egui::Painter,
        view: Rect,
        backdrop: Backdrop,
        inset: Option<Inset>,
    ) {
        let Some(shown) = self.at(|spot| spot == Spot::Behind) else {
            return;
        };
        painter.rect_filled(view, 0.0, color(backdrop.average()));
        if let Some(inset) = inset {
            let size = view.size() * vec2(inset.half.x, inset.half.y);
            let frame = Rect::from_center_size(view.center(), size);
            painter.rect_filled(frame, 0.0, color(inset.color));
        }
        painter.image(shown.texture.id(), shown.rect(view), FULL, shown.tint());
    }

    pub fn paint_front(&self, painter: &egui::Painter, view: Rect) {
        if let Some(shown) = self.at(|spot| spot != Spot::Behind) {
            painter.image(shown.texture.id(), shown.rect(view), FULL, shown.tint());
        }
    }

    pub fn interact(&mut self, ctx: &egui::Context, view: Rect) {
        self.room = view.size();
        let Some(shown) = self.shown.as_mut() else {
            return;
        };
        if shown.is_minimized {
            if thumbnail(ctx, view, shown) {
                shown.is_minimized = false;
                ctx.request_repaint();
            }
            return;
        }
        let whole = shown.rect(view);
        let seen = whole.intersect(view);
        if !seen.is_positive() {
            shown.settle(shown.spot, view.size());
            return;
        }
        let bar = bar(seen, view);
        let is_locked = shown.is_locked;
        let reach = if is_locked { bar } else { seen.union(bar) };
        let area = egui::Area::new(egui::Id::unique("reference"))
            .fixed_pos(reach.min)
            .constrain(false);
        let pressed = area.show(ctx, |ui| {
            ui.set_clip_rect(view);
            if !is_locked {
                shown.handle(ui, view, whole, seen);
            }
            bar_buttons(ui, bar)
        });
        match pressed.inner {
            Some(Press::Minimize) => shown.is_minimized = true,
            Some(Press::Remove) => self.shown = None,
            None => return,
        }
        ctx.request_repaint();
    }

    pub fn controls(&mut self, ui: &mut egui::Ui, is_free: bool) -> Option<Wish> {
        let mut wish = None;
        let mut leave = false;
        let room = self.room;
        Card::new("Imagem de referência").show(ui, |ui| {
            let names = [
                ("Abrir…", "PNG, JPG ou WebP do computador"),
                ("Colar", "Usa a imagem copiada, por exemplo do navegador (Ctrl+V)"),
            ];
            let chosen = ui.add_enabled_ui(is_free, |ui| actions(ui, 2, &names)).inner;
            wish = chosen.map(|index| [Wish::Open, Wish::Paste][index]);
            let Some(shown) = &mut self.shown else {
                ui.weak("Coloque uma foto ou desenho na cena para se guiar. Ela nunca sai na imagem exportada.");
                return;
            };
            ui.add(egui::Label::new(egui::RichText::new(&shown.name).weak()).truncate());
            if let Some(spot) = choices(ui, 3, shown.spot, &SPOTS) {
                shown.settle(spot, room);
                shown.is_minimized = false;
            }
            let hint = "0% some; 100% fica opaca";
            slider(ui, "Opacidade", hint, &mut shown.opacity, 0.0..=1.0, &PERCENT);
            let hint = "Também com a roda do mouse ou pelos cantos da imagem";
            slider(ui, "Tamanho", hint, &mut shown.height, LEAST..=MOST, &PERCENT);
            let hint = "Travada, a imagem não se move e o mouse passa direto para o manequim";
            switch(ui, "Travada", hint, &mut shown.is_locked);
            let hint = "Vira uma miniatura no canto da tela; clique nela para abrir de novo";
            switch(ui, "Minimizada", hint, &mut shown.is_minimized);
            let names = [
                ("Reposicionar", "Volta ao lugar padrão"),
                ("Apagar", "Tira a imagem da cena; o arquivo não é apagado"),
            ];
            match actions(ui, 2, &names) {
                Some(0) => shown.settle(shown.spot, room),
                Some(_) => leave = true,
                None => {}
            }
        });
        if leave {
            self.shown = None;
        }
        wish
    }
}

fn bar(seen: Rect, view: Rect) -> Rect {
    let size = vec2(2.0 * BUTTON + BUTTON_GAP, BUTTON);
    let is_roomy = seen.width() > 2.0 * size.x && seen.height() > 3.0 * size.y;
    let corner = if is_roomy {
        seen.right_top() + vec2(-size.x - INSET, INSET)
    } else {
        seen.right_top() - size - vec2(0.0, INSET)
    };
    let room = view.shrink(BUTTON_GAP);
    let last = (room.max - size).max(room.min);
    let bar = Rect::from_min_size(corner.clamp(room.min, last), size);
    let taken = Rect::from_min_max(
        view.right_top() - vec2(PANELS_CORNER, 0.0),
        view.right_top() + vec2(0.0, PANELS_CORNER),
    );
    if bar.intersects(taken) {
        bar.translate(vec2(taken.left() - bar.right(), 0.0))
    } else {
        bar
    }
}

fn bar_buttons(ui: &mut egui::Ui, bar: Rect) -> Option<Press> {
    let buttons = [
        (Press::Minimize, Icon::Minimize, "Minimizar a imagem"),
        (Press::Remove, Icon::Remove, "Apagar a imagem da cena"),
    ];
    let mut pressed = None;
    for (index, (press, icon, hint)) in buttons.into_iter().enumerate() {
        let corner = bar.min + vec2((BUTTON + BUTTON_GAP) * index as f32, 0.0);
        let area = Rect::from_min_size(corner, egui::Vec2::splat(BUTTON));
        let response = ui.allocate_rect(area, Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
        let (fill, line) = match (response.hovered(), press) {
            (true, Press::Minimize) => (ACCENT, Color32::WHITE),
            (true, Press::Remove) => (DANGER, Color32::WHITE),
            (false, _) => (Color32::from_black_alpha(150), Color32::from_gray(225)),
        };
        let border = Stroke::new(1.0, Color32::from_white_alpha(70));
        ui.painter()
            .rect(area, 5.0, fill, border, StrokeKind::Inside);
        paint_icon(ui.painter(), area.center(), icon, line);
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.on_hover_text(hint).clicked() {
            pressed = Some(press);
        }
    }
    pressed
}

fn thumbnail_rect(view: Rect, aspect: f32) -> Rect {
    let height = THUMBNAIL.y.min(THUMBNAIL.x / aspect);
    let size = vec2(height * aspect, height).max(egui::Vec2::splat(BUTTON));
    Rect::from_min_size(view.max - egui::Vec2::splat(MARGIN) - size, size)
}

fn thumbnail(ctx: &egui::Context, view: Rect, shown: &Shown) -> bool {
    let rect = thumbnail_rect(view, shown.aspect);
    let area = egui::Area::new(egui::Id::unique("reference thumbnail"))
        .fixed_pos(rect.min)
        .constrain(false);
    let response = area.show(ctx, |ui| {
        ui.set_clip_rect(view);
        let response = ui.allocate_rect(rect, Sense::click());
        let line = match response.hovered() {
            true => Stroke::new(2.0, ACCENT),
            false => Stroke::new(1.0, Color32::from_gray(150)),
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, Color32::from_gray(30));
        painter.image(shown.texture.id(), rect, FULL, Color32::WHITE);
        painter.rect_stroke(rect, 0.0, line, StrokeKind::Outside);
        let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        response.on_hover_text("Abrir a imagem de novo")
    });
    response.inner.clicked()
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

fn color(linear: glam::Vec3) -> Color32 {
    egui::Rgba::from_rgb(linear.x, linear.y, linear.z).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::overflow;

    fn photo(width: usize, height: usize) -> Photo {
        Photo {
            size: [width, height],
            pixels: vec![200; width * height * 4],
            name: "uma foto com nome bem comprido para caber na coluna.png".to_owned(),
        }
    }

    #[test]
    fn every_spot_shows_the_whole_picture_inside_the_view() {
        let ctx = egui::Context::default();
        let view = Rect::from_min_size(egui::pos2(10.0, 40.0), vec2(800.0, 700.0));
        for (width, height) in [(40, 10), (10, 40), (20, 20)] {
            let mut picture = Picture::default();
            picture.interact(&ctx, view);
            picture.put(&ctx, photo(width, height));
            let shown = picture.shown.as_mut().unwrap();
            for (spot, ..) in SPOTS {
                shown.settle(spot, view.size());
                let rect = shown.rect(view);
                assert!(view.expand(0.1).contains_rect(rect), "{spot:?} {rect:?}");
                let aspect = width as f32 / height as f32;
                assert!((rect.aspect_ratio() - aspect).abs() < 1e-3);
            }
            shown.settle(Spot::Beside, view.size());
            assert!(shown.rect(view).right() < view.center().x);
        }
    }

    #[test]
    fn the_controls_fit_in_the_side_panel() {
        let mut picture = Picture {
            shown: None,
            room: vec2(800.0, 700.0),
        };
        let check = |picture: &mut Picture| {
            let extra = overflow(|ui| {
                picture.controls(ui, true);
            });
            assert!(extra <= 0.5, "passou {extra} pontos");
        };
        check(&mut picture);
        picture.put(&egui::Context::default(), photo(30, 20));
        check(&mut picture);
    }

    fn click(ctx: &egui::Context, picture: &mut Picture, view: Rect, at: Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = egui::Event::PointerMoved(at);
        for events in [vec![], vec![moved], vec![button(true)], vec![button(false)]] {
            let input = egui::RawInput {
                screen_rect: Some(view),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| picture.interact(ui.ctx(), view));
            output.textures_delta.clear();
        }
    }

    #[test]
    fn the_picture_can_be_minimized_restored_and_removed_in_every_spot() {
        let view = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 700.0));
        for (spot, ..) in SPOTS {
            for (width, height) in [(40, 10), (10, 40), (20, 20)] {
                let ctx = egui::Context::default();
                let mut picture = Picture::default();
                picture.put(&ctx, photo(width, height));
                let shown = picture.shown.as_mut().unwrap();
                shown.settle(spot, view.size());
                let (rect, aspect) = (shown.rect(view), shown.aspect);
                let bar = bar(rect.intersect(view), view);
                assert!(view.contains_rect(bar));
                let half = BUTTON / 2.0;
                let minimize = bar.min + egui::Vec2::splat(half);
                click(&ctx, &mut picture, view, minimize);
                assert!(picture.shown.as_ref().unwrap().is_minimized);
                assert!(picture.at(|_| true).is_none());
                let small = thumbnail_rect(view, aspect);
                assert!(view.contains_rect(small));
                click(&ctx, &mut picture, view, small.center());
                let shown = picture.at(|_| true).unwrap();
                assert_eq!((shown.spot, shown.rect(view)), (spot, rect));
                click(&ctx, &mut picture, view, bar.max - egui::Vec2::splat(half));
                assert!(picture.shown.is_none());
            }
        }
    }
}
