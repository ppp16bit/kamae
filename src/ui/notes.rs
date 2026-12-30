use eframe::egui::{
    self, Area, Color32, CursorIcon, FontId, Id, Key, KeyboardShortcut, Modifiers, Order, Pos2,
    Stroke, TextEdit,
};
use glam::{Quat, Vec2, Vec3};

use crate::annotation::{Letterer, Placed};
use crate::core::camera::OrbitCamera;
use crate::core::diagram::InkVertex;
use crate::core::note::{
    LEAST_LETTER, MOST_LETTER, MOST_LETTERS, Note, Pin, Place, Spot, facing, letter_for, standing,
    straightened,
};
use crate::core::prop::{Prop, Shape};
use crate::core::prop_gesture::PropGesture;
use crate::core::studio::Studio;
use crate::ui::kit::{ACCENT, Scale, actions, ink, section, slider, switch};
use crate::ui::look::PENCILS;
use crate::ui::posing::{AXIS_COLORS, PUSH_PER_POINT, Posing};
use crate::ui::ring::{Ring, RingGrab, ring_at, rings_around};
use crate::ui::viewport::{Projection, wants_to_pan};

const CAPITAL: f32 = 0.693;
const PIN_GRAB: f32 = 9.0;
const LEAST_FONT: f32 = 12.0;
const MOST_FONT: f32 = 64.0;
const ROOM: f32 = 1.15;
const WIDEST: f32 = 4000.0;
const HINT: &str = "Escreva a nota";
const COPY_STEP: Vec2 = Vec2::new(1.0, -2.0);
const ASIDE: Vec3 = Vec3::new(0.24, 0.12, 0.1);
const LETTER_SIZE: Scale = Scale {
    times: 100.0,
    suffix: " cm",
    decimals: 1,
    logarithmic: true,
};

#[derive(Clone, Copy)]
pub struct Desk<'a> {
    pub view: Projection<'a>,
    pub frame: Vec2,
    pub posing: &'a Posing,
    pub has_floor: bool,
}

impl Desk<'_> {
    fn half_height(&self, at: Vec3) -> f32 {
        self.view.camera.view_height_at(at) / 2.0 * self.frame.y
    }

    fn pins(&self, studio: &Studio) -> Vec<Option<Spot>> {
        let pins = studio.notes().iter().map(Note::pin);
        pins.map(|pin| self.posing.pinned(studio, pin?)).collect()
    }

    fn touch(&self, studio: &Studio, position: Pos2) -> Option<(Pin, Spot)> {
        let (pin, _) = self
            .posing
            .touch(self.view, studio, position, self.has_floor)?;
        Some((pin, self.posing.pinned(studio, pin)?))
    }

    fn beside(&self, point: Vec3) -> Vec3 {
        let camera = self.view.camera;
        let (right, up) = camera.sides();
        let aspect = self.view.rect.aspect_ratio();
        let seen = camera.project(point, aspect).unwrap_or_default() / self.frame;
        let outward = if seen.x < 0.0 { -1.0 } else { 1.0 };
        let across = if seen.x.abs() > 0.45 {
            -outward
        } else {
            outward
        };
        let above = if seen.y > 0.75 { -1.0 } else { 1.0 };
        let step = right * ASIDE.x * across + up * ASIDE.y * above - camera.forward() * ASIDE.z;
        step * self.half_height(point)
    }

    fn in_the_air(&self, position: Pos2) -> Option<Vec3> {
        let camera = self.view.camera;
        self.view
            .ray(position)
            .hit_plane(camera.target, camera.forward())
    }
}

#[derive(Clone, Copy, Debug)]
enum Grip {
    Text { index: usize, point: Vec3 },
    Pin(usize),
    Ring { index: usize, grab: RingGrab },
}

impl Grip {
    fn note(self) -> usize {
        match self {
            Self::Text { index, .. } | Self::Pin(index) | Self::Ring { index, .. } => index,
        }
    }
}

struct Hold {
    grip: Grip,
    plate: Prop,
    gesture: PropGesture,
    before: Studio,
}

#[derive(Default)]
enum Mode {
    #[default]
    Rest,
    Placing,
    Pinning(usize),
    Held(Box<Hold>),
    Writing {
        index: usize,
        before: Box<Studio>,
        is_focused: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Write,
    Pin,
    Release,
}

pub struct Notes {
    letterer: Letterer,
    placed: Vec<Option<Placed>>,
    selected: Option<usize>,
    hovered: Option<Grip>,
    aim: Option<Pos2>,
    mode: Mode,
    color: Vec3,
    outline: bool,
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            letterer: Letterer::default(),
            placed: Vec::new(),
            selected: None,
            hovered: None,
            aim: None,
            mode: Mode::Rest,
            color: PENCILS[0].1,
            outline: true,
        }
    }
}

impl Notes {
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn select(&mut self, index: usize) {
        self.selected = Some(index);
    }

    pub fn deselect(&mut self) {
        self.selected = None;
    }

    pub fn is_placing(&self) -> bool {
        matches!(self.mode, Mode::Placing)
    }

    pub fn is_aiming(&self) -> bool {
        matches!(self.mode, Mode::Placing | Mode::Pinning(_))
    }

    pub fn is_held(&self) -> bool {
        matches!(self.mode, Mode::Held(_))
    }

    pub fn is_engaged(&self) -> bool {
        !matches!(self.mode, Mode::Rest) || self.hovered.is_some()
    }

    pub fn toggle_placing(&mut self) {
        self.mode = match self.mode {
            Mode::Placing => Mode::Rest,
            _ => Mode::Placing,
        };
    }

    pub fn apply(&mut self, change: Change, studio: &mut Studio) {
        let Some(index) = self.selected else {
            return;
        };
        match change {
            Change::Write => self.begin_writing(index, studio.clone()),
            Change::Pin => self.mode = Mode::Pinning(index),
            Change::Release => {
                let placed = self.placed.get(index).and_then(Option::as_ref);
                if let (Some(placed), Some(note)) = (placed, studio.notes_mut().get_mut(index)) {
                    note.put(None, placed.center, placed.rotation);
                }
            }
        }
    }

    pub fn duplicate(&mut self, studio: &mut Studio) {
        let note = self.selected.and_then(|index| studio.notes().get(index));
        if let Some(mut note) = note.cloned() {
            let step = COPY_STEP * note.letter;
            note.move_by(note.rotation * step.extend(0.0));
            self.selected = studio.add_note(note).or(self.selected);
        }
    }

    pub fn remove(&mut self, studio: &mut Studio) {
        if let Some(index) = self.selected.take() {
            studio.remove_note(index);
        }
    }

    pub fn finish(&mut self, studio: &mut Studio) -> Option<Studio> {
        let mode = std::mem::take(&mut self.mode);
        let Mode::Writing { index, before, .. } = mode else {
            return None;
        };
        let note = studio.notes_mut().get_mut(index)?;
        note.text.truncate(note.text.trim_end().len());
        if note.text.is_empty() {
            studio.remove_note(index);
            self.selected = None;
        }
        Some(*before)
    }

    fn begin_writing(&mut self, index: usize, before: Studio) {
        self.selected = Some(index);
        self.hovered = None;
        self.mode = Mode::Writing {
            index,
            before: Box::new(before),
            is_focused: false,
        };
    }

    fn forget_missing(&mut self, count: usize) {
        self.selected = self.selected.filter(|index| *index < count);
        let index = match &self.mode {
            Mode::Pinning(index) | Mode::Writing { index, .. } => *index,
            Mode::Held(hold) => hold.grip.note(),
            Mode::Rest | Mode::Placing => return,
        };
        if index >= count {
            self.mode = Mode::Rest;
        }
    }

    fn arrange(&mut self, desk: &Desk, studio: &Studio) {
        self.placed = self.letterer.place(studio.notes(), &desk.pins(studio));
    }

    fn rings(&self, view: Projection) -> Vec<Ring> {
        let placed = self
            .selected
            .and_then(|index| self.placed.get(index)?.as_ref());
        placed.map_or_else(Vec::new, |placed| {
            let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| Some(placed.rotation * axis));
            let rings = rings_around(view, placed.center, axes, placed.half.length() * ROOM);
            let is_covered = |position: Pos2| placed.pick(&view.ray(position)).is_some();
            let rings = rings.into_iter();
            rings.map(|ring| ring.without(view, is_covered)).collect()
        })
    }

    fn grip_at(&self, desk: &Desk, studio: &Studio, position: Pos2) -> Option<Grip> {
        let view = desk.view;
        if let Some(index) = self.selected
            && let Some(placed) = self.placed.get(index)?.as_ref()
        {
            let pin = placed.leader().and_then(|[pin, _]| view.position(pin));
            if pin.is_some_and(|pin| pin.distance(position) < PIN_GRAB) {
                return Some(Grip::Pin(index));
            }
            if let Some(grab) = ring_at(&self.rings(view), view, position) {
                return Some(Grip::Ring { index, grab });
            }
        }
        let ray = view.ray(position);
        let away = |point: Vec3| point.distance_squared(ray.origin);
        let placed = self.placed.iter().enumerate();
        let hits = placed.filter_map(|(index, placed)| {
            let point = placed.as_ref()?.pick(&ray)?;
            Some((index, point))
        });
        let (index, point) = hits.min_by(|a, b| away(a.1).total_cmp(&away(b.1)))?;
        let solid = desk.posing.touch(view, studio, position, false);
        let is_seen = solid.is_none_or(|(_, solid)| away(point) < away(solid));
        is_seen.then_some(Grip::Text { index, point })
    }

    fn hold(&self, desk: &Desk, studio: &Studio, grip: Grip) -> Option<Hold> {
        let placed = self.placed.get(grip.note())?.as_ref()?;
        let forward = desk.view.camera.forward();
        let mut plate = Prop::new(Shape::Box);
        (plate.position, plate.rotation) = (placed.center, placed.rotation);
        let gesture = match grip {
            Grip::Text { point, .. } => PropGesture::drag(&plate, point, forward),
            Grip::Pin(_) => PropGesture::drag(&plate, plate.position, forward),
            Grip::Ring { grab, .. } => PropGesture::turn(&plate, grab.axis, grab.point, forward),
        };
        Some(Hold {
            grip,
            plate,
            gesture,
            before: studio.clone(),
        })
    }

    pub fn interact(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        desk: &Desk,
        studio: &mut Studio,
    ) -> Option<Studio> {
        self.forget_missing(studio.notes().len());
        self.arrange(desk, studio);
        let (pointer, pressed, down, escape) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.key_pressed(Key::Escape),
            )
        });
        let over = response.contains_pointer() && !wants_to_pan(ui);
        self.aim = None;
        match &self.mode {
            Mode::Rest => {
                self.hovered = pointer
                    .filter(|_| over && (!down || pressed))
                    .and_then(|position| self.grip_at(desk, studio, position));
                if escape {
                    self.selected = None;
                }
                if pressed && over {
                    self.selected = self.hovered.map(Grip::note);
                    let hold = self.hovered.and_then(|grip| self.hold(desk, studio, grip));
                    if let Some(hold) = hold {
                        self.mode = Mode::Held(Box::new(hold));
                    }
                }
                None
            }
            Mode::Placing | Mode::Pinning(_) => {
                self.hovered = None;
                if escape {
                    self.mode = Mode::Rest;
                    return None;
                }
                let position = pointer.filter(|_| over)?;
                let touched = desk.touch(studio, position);
                self.aim = touched.and(Some(position));
                if response.clicked() {
                    return self.put(desk, studio, position, touched);
                }
                None
            }
            Mode::Held(_) => self.drag(ui, response, desk, studio, escape),
            Mode::Writing { .. } => None,
        }
    }

    fn put(
        &mut self,
        desk: &Desk,
        studio: &mut Studio,
        position: Pos2,
        touched: Option<(Pin, Spot)>,
    ) -> Option<Studio> {
        let before = studio.clone();
        if let Mode::Pinning(index) = self.mode {
            touched?;
            self.mode = Mode::Rest;
            let placed = self.placed.get(index)?.as_ref()?;
            let note = studio.notes_mut().get_mut(index)?;
            note.put(touched, placed.center, placed.rotation);
            return Some(before);
        }
        self.mode = Mode::Rest;
        let (at, center) = match touched {
            Some((_, Spot { point, .. })) => (point, point + desk.beside(point)),
            None => {
                let point = desk.in_the_air(position)?;
                (point, point)
            }
        };
        let mut note = Note {
            letter: letter_for(desk.half_height(at)),
            color: self.color,
            outline: self.outline,
            ..Note::new(Place::World(center))
        };
        note.put(touched, center, standing(desk.view.camera));
        if let Some(index) = studio.add_note(note) {
            self.begin_writing(index, before);
        }
        None
    }

    fn drag(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        desk: &Desk,
        studio: &mut Studio,
        escape: bool,
    ) -> Option<Studio> {
        let Mode::Held(hold) = &mut self.mode else {
            return None;
        };
        if escape {
            *studio = hold.before.clone();
            self.mode = Mode::Rest;
            return None;
        }
        let (pointer, scroll, is_down) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.smooth_scroll_delta().y,
                input.pointer.primary_down(),
            )
        });
        let index = hold.grip.note();
        if let Some(position) = pointer.filter(|_| response.dragged()) {
            let pin = studio.notes().get(index).and_then(Note::pin);
            let mut pinned = pin.and_then(|pin| Some((pin, desk.posing.pinned(studio, pin)?)));
            if let Grip::Pin(_) = hold.grip {
                pinned = desk.touch(studio, position).or(pinned);
            } else {
                let ray = desk.view.ray(position);
                hold.gesture.push(scroll * PUSH_PER_POINT);
                hold.gesture.update(&mut hold.plate, &ray, None);
            }
            if let Some(note) = studio.notes_mut().get_mut(index) {
                note.put(pinned, hold.plate.position, hold.plate.rotation);
            }
        }
        if is_down {
            return None;
        }
        let Mode::Held(hold) = std::mem::take(&mut self.mode) else {
            return None;
        };
        if let (Grip::Text { .. }, true) = (hold.grip, response.double_clicked()) {
            self.begin_writing(index, hold.before);
            return None;
        }
        Some(hold.before)
    }

    pub fn write(
        &mut self,
        ctx: &egui::Context,
        desk: &Desk,
        studio: &mut Studio,
    ) -> Option<Studio> {
        self.arrange(desk, studio);
        let Mode::Writing {
            index, is_focused, ..
        } = &mut self.mode
        else {
            return None;
        };
        let index = *index;
        let placed = self.placed.get(index).and_then(Option::as_ref);
        let (Some(center), Some(note)) = (
            placed.and_then(|placed| desk.view.position(placed.center)),
            studio.notes_mut().get_mut(index),
        ) else {
            return self.finish(studio);
        };
        let is_ready = *is_focused || !ctx.input(|input| input.pointer.any_click());
        let id = Id::unique("note_text");
        let point = placed.map_or(Vec3::ZERO, |placed| placed.center);
        let size = note.letter / desk.view.world_size(1.0, point).max(1e-6) / CAPITAL;
        let font = FontId::proportional(size.clamp(LEAST_FONT, MOST_FONT));
        let [r, g, b] = note.color.to_array();
        let ink = Color32::from(egui::Rgba::from_rgb(r, g, b));
        let paper = match note.color.element_sum() < 1.0 {
            true => Color32::WHITE,
            false => Color32::from_gray(30),
        };
        let text = &mut note.text;
        let area = Area::new(Id::unique("note_editor"))
            .order(Order::Foreground)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(center)
            .constrain(false);
        let shown = area.show(ctx, |ui| {
            ui.set_max_width(WIDEST);
            let frame = egui::Frame::new()
                .fill(paper)
                .stroke(Stroke::new(1.0, ACCENT))
                .corner_radius(3.0)
                .inner_margin(4.0);
            let frame = frame.show(ui, |ui| {
                let sample = if text.is_empty() { HINT } else { text.as_str() };
                let sample = sample.to_owned();
                let room = 2.0 * font.size;
                let galley = ui.painter().layout_no_wrap(sample, font.clone(), ink);
                let field = TextEdit::multiline(text)
                    .id(id)
                    .font(font)
                    .text_color(ink)
                    .frame(egui::Frame::NONE)
                    .margin(0.0)
                    .desired_rows(1)
                    .desired_width(galley.size().x + room)
                    .align(egui::Align2::CENTER_TOP)
                    .char_limit(MOST_LETTERS)
                    .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    .hint_text(egui::RichText::new(HINT).color(Color32::from_gray(125)));
                ui.add(field)
            });
            frame.inner
        });
        if shown.inner.changed() {
            ctx.request_repaint();
        }
        let was_focused = std::mem::replace(is_focused, is_ready);
        if !was_focused {
            if is_ready {
                ctx.memory_mut(|memory| memory.request_focus(id));
            }
            ctx.request_repaint();
            return None;
        }
        let is_done = ctx.input(|input| {
            input.key_pressed(Key::Escape)
                || (input.key_pressed(Key::Enter) && !input.modifiers.shift)
        });
        if is_done || !shown.inner.has_focus() {
            ctx.memory_mut(|memory| memory.surrender_focus(id));
            return self.finish(studio);
        }
        None
    }

    pub fn ink(&mut self, desk: &Desk, studio: &Studio) -> Vec<InkVertex> {
        self.arrange(desk, studio);
        let written = match self.mode {
            Mode::Writing { index, .. } => Some(index),
            _ => None,
        };
        let eye = desk.view.camera.eye();
        let notes = studio.notes().iter().zip(&self.placed).enumerate();
        notes
            .filter_map(|(index, (note, placed))| {
                let is_shown = written != Some(index);
                Some(placed.as_ref()?.ink(note, eye, is_shown))
            })
            .flatten()
            .collect()
    }

    pub fn paint(&self, painter: &egui::Painter, desk: &Desk) {
        if let Some(aim) = self.aim {
            painter.circle(aim, 4.5, ACCENT, Stroke::new(1.5, Color32::WHITE));
        }
        if matches!(self.mode, Mode::Writing { .. }) {
            return;
        }
        let view = desk.view;
        let engaged = match &self.mode {
            Mode::Held(hold) => Some(hold.grip),
            _ => self.hovered,
        };
        let hovered = engaged.map(Grip::note);
        for (index, placed) in self.placed.iter().enumerate() {
            let is_selected = self.selected == Some(index);
            let Some(placed) = placed
                .as_ref()
                .filter(|_| is_selected || hovered == Some(index))
            else {
                continue;
            };
            let line = Stroke::new(if is_selected { 1.5 } else { 1.0 }, ACCENT);
            let corners = placed.corners().map(|corner| view.position(corner));
            if let Some(corners) = corners.into_iter().collect::<Option<Vec<Pos2>>>() {
                painter.add(egui::Shape::closed_line(corners, line));
            }
            if let (true, Some([pin, _])) = (is_selected, placed.leader())
                && let Some(pin) = view.position(pin)
            {
                painter.circle_stroke(pin, 7.0, line);
            }
        }
        let turning = match engaged {
            Some(Grip::Ring { grab, .. }) => Some(grab.index),
            _ => None,
        };
        for ring in self.rings(view) {
            let is_engaged = turning == Some(ring.index);
            if is_engaged || !self.is_held() {
                ring.paint(painter, view, AXIS_COLORS[ring.index], is_engaged);
            }
        }
    }

    pub fn cursor(&self) -> Option<CursorIcon> {
        match self.mode {
            Mode::Placing | Mode::Pinning(_) => Some(CursorIcon::Crosshair),
            Mode::Held(_) => Some(CursorIcon::Grabbing),
            _ => self.hovered.map(|_| CursorIcon::Grab),
        }
    }

    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        note: &mut Note,
        camera: &OrbitCamera,
    ) -> Option<Change> {
        let mut change = None;
        section(ui, "Nota", |ui| {
            let write = ("Editar texto", "Ou dois cliques na nota");
            let place = match note.pin() {
                Some(_) => (
                    "Soltar do ponto",
                    "Tira a linha; a nota fica onde está na cena",
                ),
                None => (
                    "Prender a um ponto",
                    "Depois clique no corpo, num objeto ou no chão",
                ),
            };
            change = match actions(ui, 2, &[write, place]) {
                Some(0) => Some(Change::Write),
                Some(_) if note.pin().is_some() => Some(Change::Release),
                Some(_) => Some(Change::Pin),
                None => None,
            };
        });
        let placed = self
            .selected
            .and_then(|index| self.placed.get(index)?.as_ref());
        let shown = placed.map_or(note.rotation, |placed| placed.rotation);
        section(ui, "Giro", |ui| {
            let turns: [(&str, &str, Quat); 2] = [
                (
                    "Para a câmera",
                    "Fica de frente para quem olha",
                    facing(camera),
                ),
                (
                    "Endireitar",
                    "Volta a ficar em pé, sem inclinar",
                    straightened(shown),
                ),
            ];
            let names = turns.map(|(name, hint, _)| (name, hint));
            if let Some(index) = actions(ui, 2, &names) {
                let turn = shown * note.rotation.inverse();
                note.rotation = (turn.inverse() * turns[index].2).normalize();
            }
        });
        section(ui, "Letra", |ui| {
            let range = LEAST_LETTER..=MOST_LETTER;
            let hint = "Altura da letra na cena";
            slider(ui, "Tamanho", hint, &mut note.letter, range, &LETTER_SIZE);
            let names = PENCILS.map(|(name, _)| (name, ""));
            if let Some(index) = actions(ui, 4, &names) {
                note.color = PENCILS[index].1;
                self.color = note.color;
            }
            let earlier = note.color;
            ink(ui, "Cor", "Cor do texto e da linha", &mut note.color, None);
            if note.color != earlier {
                self.color = note.color;
            }
            let hint = "A borda clara ou escura em volta do texto e da linha";
            if switch(ui, "Contorno", hint, &mut note.outline).clicked() {
                self.outline = note.outline;
            }
        });
        change
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Rect;

    use super::*;
    use crate::core::note::Thing;
    use crate::ui::overflow;

    const WINDOW: Rect = Rect {
        min: Pos2::ZERO,
        max: Pos2::new(600.0, 600.0),
    };

    struct Bench {
        ctx: egui::Context,
        notes: Notes,
        studio: Studio,
        posing: Posing,
        camera: OrbitCamera,
        history: Vec<Studio>,
        time: f64,
    }

    impl Bench {
        fn new() -> Self {
            let studio = Studio::default();
            let mut bench = Self {
                ctx: egui::Context::default(),
                notes: Notes::default(),
                posing: Posing::new(&studio),
                studio,
                camera: OrbitCamera::default(),
                history: Vec::new(),
                time: 0.0,
            };
            bench.frame(Vec::new());
            bench
        }

        fn frame(&mut self, events: Vec<egui::Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(WINDOW),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let mut output = ctx.run_ui(input, |ui| {
                let response = ui.allocate_rect(WINDOW, egui::Sense::click_and_drag());
                let desk = Desk {
                    view: Projection {
                        camera: &self.camera,
                        rect: WINDOW,
                    },
                    frame: Vec2::splat(0.9),
                    posing: &self.posing,
                    has_floor: false,
                };
                let before = self.notes.interact(ui, &response, &desk, &mut self.studio);
                self.history.extend(before);
                let before = self.notes.write(ui.ctx(), &desk, &mut self.studio);
                self.history.extend(before);
                self.notes.ink(&desk, &self.studio);
                self.notes.paint(ui.painter(), &desk);
            });
            output.textures_delta.clear();
            self.history.retain(|before| *before != self.studio);
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            self.frame(vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![egui::Event::PointerMoved(from)]);
            self.button(from, true);
            self.frame(vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
            self.frame(vec![egui::Event::PointerMoved(to)]);
            self.button(to, false);
            self.time += 1.0;
            self.frame(Vec::new());
        }

        fn click(&mut self, at: Pos2) {
            self.drag(at, at);
        }

        fn key(&mut self, key: Key) {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn add(&mut self, at: Pos2, text: &str) {
            self.notes.toggle_placing();
            self.click(at);
            self.frame(Vec::new());
            self.frame(vec![egui::Event::Text(text.to_owned())]);
            self.key(Key::Enter);
            self.frame(Vec::new());
        }

        fn view(&self) -> Projection<'_> {
            Projection {
                camera: &self.camera,
                rect: WINDOW,
            }
        }

        fn center(&self, index: usize) -> Pos2 {
            let center = self.notes.placed[index].as_ref().unwrap().center;
            self.view().position(center).unwrap()
        }
    }

    #[test]
    fn a_click_on_the_body_pins_the_note_and_a_click_beside_it_does_not() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(300.0, 250.0), "peso");
        bench.add(Pos2::new(60.0, 60.0), "estudo");
        let [pinned, free] = bench.studio.notes() else {
            panic!("{:?}", bench.studio.notes());
        };
        assert_eq!(
            (pinned.text.as_str(), free.text.as_str()),
            ("peso", "estudo")
        );
        assert!(matches!(
            pinned.pin().unwrap().thing,
            Thing::Body { figure: 0, .. }
        ));
        assert!(free.pin().is_none());
        assert!(bench.center(1).distance(Pos2::new(60.0, 60.0)) < 1.0);
        assert_eq!(bench.history.len(), 2);
        assert!(!bench.notes.is_placing());
    }

    #[test]
    fn a_pinned_note_follows_the_body_and_keeps_its_distance() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(300.0, 250.0), "peso");
        let before = bench.center(0);
        let size = |bench: &Bench| {
            let corners = bench.notes.placed[0].as_ref().unwrap().corners();
            let [a, b] = [0, 1].map(|side| bench.view().position(corners[side]).unwrap());
            a.distance(b)
        };
        let (front, turn) = (size(&bench), bench.studio.notes()[0].rotation);
        bench.studio.active_mut().pose.root_position.x += 0.2;
        bench.frame(Vec::new());
        assert!((bench.center(0) - before).x > 10.0);
        bench.camera.yaw += 1.2;
        bench.frame(Vec::new());
        assert!(size(&bench) < 0.5 * front, "de lado a placa estreita");
        assert_eq!(bench.studio.notes()[0].rotation, turn);
    }

    #[test]
    fn a_pinned_note_turns_with_the_body_and_a_released_one_stops() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(300.0, 250.0), "peso");
        let plate = |bench: &Bench| {
            let placed = bench.notes.placed[0].as_ref().unwrap();
            (placed.center, placed.rotation, placed.pin)
        };
        let (center, rotation, pin) = plate(&bench);
        let gap = center.distance(pin.unwrap());
        let turn = Quat::from_rotation_y(0.8);
        let spin = |bench: &mut Bench| {
            let pose = &mut bench.studio.active_mut().pose;
            let earlier = pose.rotation(crate::core::skeleton::Bone::Pelvis);
            pose.set_rotation(crate::core::skeleton::Bone::Pelvis, turn * earlier);
            bench.frame(Vec::new());
        };
        spin(&mut bench);
        let (turned_center, turned, pin) = plate(&bench);
        assert!(turned.angle_between(turn * rotation) < 1e-2);
        assert!((turned_center.distance(pin.unwrap()) - gap).abs() < 1e-4);

        bench.notes.select(0);
        bench.notes.apply(Change::Release, &mut bench.studio);
        spin(&mut bench);
        let (center, rotation, pin) = plate(&bench);
        assert!(center.distance(turned_center) < 1e-4 && pin.is_none());
        assert!(rotation.angle_between(turned) < 1e-2);
    }

    #[test]
    fn a_ring_turns_the_note_in_place_and_a_hidden_note_is_not_picked() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(300.0, 250.0), "peso");
        let (center, turn) = (bench.center(0), bench.studio.notes()[0].rotation);
        let rings = bench.notes.rings(bench.view());
        let free = (0..360).step_by(3).map(|angle| {
            let away = egui::Vec2::angled((angle as f32).to_radians());
            center + away * crate::ui::ring::RING_RADIUS
        });
        let start = free
            .into_iter()
            .find(|spot| ring_at(&rings, bench.view(), *spot).is_some())
            .unwrap();
        bench.drag(start, start + egui::vec2(30.0, 40.0));
        assert_ne!(bench.studio.notes()[0].rotation, turn);
        assert!(bench.center(0).distance(center) < 0.5);
        assert_eq!(bench.history.len(), 2);

        bench.notes.deselect();
        let desk = |bench: &Bench, behind: f32| {
            let chest = bench.studio.active().pose.root_position + Vec3::Y * 0.3;
            let place = chest + bench.camera.forward() * behind;
            Note {
                text: "atras".to_owned(),
                rotation: standing(&bench.camera),
                ..Note::new(Place::World(place))
            }
        };
        for (behind, is_picked) in [(-0.6, true), (0.6, false)] {
            let note = desk(&bench, behind);
            bench.studio.remove_note(0);
            bench.studio.add_note(note);
            bench.frame(Vec::new());
            let at = bench.center(0);
            bench.frame(vec![egui::Event::PointerMoved(at)]);
            assert_eq!(bench.notes.hovered.is_some(), is_picked, "{behind}");
        }
    }

    #[test]
    fn the_field_grows_with_the_text_and_stays_in_one_line() {
        let mut bench = Bench::new();
        bench.notes.toggle_placing();
        bench.click(Pos2::new(300.0, 60.0));
        let field = |bench: &Bench| {
            let id = Id::unique("note_editor");
            bench.ctx.memory(|memory| memory.area_rect(id)).unwrap()
        };
        bench.frame(vec![egui::Event::Text("a".to_owned())]);
        bench.frame(Vec::new());
        let start = field(&bench);
        for letter in "peso do corpo inteiro".chars() {
            bench.frame(vec![egui::Event::Text(letter.to_string())]);
            assert!((field(&bench).height() - start.height()).abs() < 1.0);
        }
        assert!(field(&bench).width() > start.width() + 40.0);
    }

    #[test]
    fn an_empty_note_goes_away_without_a_trace() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(60.0, 60.0), "  ");
        assert!(bench.studio.notes().is_empty());
        assert!(bench.history.is_empty());
        bench.notes.toggle_placing();
        bench.key(Key::Escape);
        assert!(!bench.notes.is_aiming());
    }

    #[test]
    fn dragging_moves_the_text_or_the_point_and_two_clicks_write_again() {
        let mut bench = Bench::new();
        bench.add(Pos2::new(300.0, 250.0), "peso");
        let pin = bench.studio.notes()[0].pin();
        let start = bench.center(0);
        let step = egui::vec2(40.0, -30.0);
        bench.drag(start, start + step);
        assert!(bench.center(0).distance(start + step) < 1.0);
        assert_eq!(bench.studio.notes()[0].pin(), pin);

        let text = bench.center(0);
        bench.drag(Pos2::new(300.0, 250.0), Pos2::new(300.0, 220.0));
        assert_ne!(bench.studio.notes()[0].pin(), pin);
        assert!(bench.center(0).distance(text) < 1.0);
        assert_eq!(bench.history.len(), 3);

        for pressed in [true, false, true, false] {
            bench.button(text, pressed);
        }
        assert!(matches!(bench.notes.mode, Mode::Writing { index: 0, .. }));
    }

    #[test]
    fn the_controls_fit_in_the_side_panel_and_change_nothing_alone() {
        let mut notes = Notes::default();
        let mut note = Note::new(Place::World(Vec3::ZERO));
        let start = note.clone();
        let extra = overflow(|ui| {
            assert_eq!(notes.controls(ui, &mut note, &OrbitCamera::default()), None);
        });
        assert!(extra <= 0.5, "passou {extra} pontos");
        assert_eq!(note, start);
    }
}
