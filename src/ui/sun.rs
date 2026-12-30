use std::f32::consts::TAU;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Stroke, vec2};
use glam::{Vec2, Vec3};

use crate::core::light::Light;
use crate::render::Ball;
use crate::ui::viewport::{Projection, wants_to_pan};

const ORBIT: f32 = 0.41;
const BALL: f32 = 13.0;
const GRAB: f32 = 19.0;
const ORBIT_STEPS: usize = 64;
const WARM: Color32 = Color32::from_rgb(255, 205, 64);
const OUTLINE: Color32 = Color32::from_rgb(60, 46, 12);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Sun,
    Shadow,
}

#[derive(Clone, Copy, Debug)]
struct Held {
    grip: Grip,
    last: Pos2,
    offset: Vec3,
    side: f32,
    before: Light,
}

#[derive(Debug, Default)]
pub struct Sun {
    pub shown: bool,
    hovered: Option<Grip>,
    held: Option<Held>,
}

impl Sun {
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn is_engaged(&self) -> bool {
        self.held.is_some() || self.hovered.is_some()
    }

    pub fn ball(&self, view: Projection, light: &Light) -> Option<Ball> {
        let engaged = match self.held {
            Some(held) => held.grip == Grip::Sun,
            None => self.hovered == Some(Grip::Sun),
        };
        self.shown.then(|| Ball {
            center: center(view, light),
            radius: view.world_size(BALL, view.camera.target),
            engaged,
        })
    }

    pub fn cursor(&self) -> Option<egui::CursorIcon> {
        if self.is_held() {
            return Some(egui::CursorIcon::Grabbing);
        }
        self.hovered.map(|_| egui::CursorIcon::Grab)
    }

    pub fn interact(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        view: Projection,
        light: &mut Light,
        top: Option<Vec3>,
    ) {
        if !self.shown {
            self.hovered = None;
            self.held = None;
            return;
        }
        let (pointer, pressed, down, escape) = ui.input(|input| {
            (
                input.pointer.latest_pos(),
                input.pointer.primary_pressed(),
                input.pointer.primary_down(),
                input.key_pressed(egui::Key::Escape),
            )
        });
        if let Some(held) = self.held {
            if escape {
                *light = held.before;
            }
            if escape || !down {
                self.held = None;
            }
        }
        if self.is_held() {
            if let Some(pointer) = pointer {
                self.drag(view, light, top, pointer);
            }
            return;
        }
        let free = response.contains_pointer() && !wants_to_pan(ui) && (!down || pressed);
        self.hovered = pointer
            .filter(|_| free)
            .and_then(|pointer| grip_at(view, light, top, pointer));
        if let (true, Some(pointer)) = (pressed, pointer) {
            self.press(view, light, top, pointer);
        }
    }

    fn press(&mut self, view: Projection, light: &Light, top: Option<Vec3>, pointer: Pos2) {
        let Some(grip) = self.hovered else {
            return;
        };
        let tip = top.and_then(|top| light.shadow_of(top));
        let offset = tip.zip(on_floor(view, pointer)).map(|(tip, at)| tip - at);
        self.held = Some(Held {
            grip,
            last: pointer,
            offset: offset.unwrap_or(Vec3::ZERO),
            side: if is_in_front(view, light) { 1.0 } else { -1.0 },
            before: *light,
        });
    }

    fn drag(&mut self, view: Projection, light: &mut Light, top: Option<Vec3>, pointer: Pos2) {
        let Some(held) = &mut self.held else {
            return;
        };
        let moved = pointer - held.last;
        held.last = pointer;
        if moved == egui::Vec2::ZERO {
            return;
        }
        match held.grip {
            Grip::Sun => {
                let size = view.rect.size().min_elem().max(1.0);
                light.go_around(Vec2::new(moved.x * held.side, -moved.y) / size);
            }
            Grip::Shadow => {
                if let (Some(top), Some(at)) = (top, on_floor(view, pointer)) {
                    light.aim_shadow(top, at + held.offset);
                }
            }
        }
    }

    pub fn paint(
        &self,
        painter: &egui::Painter,
        view: Projection,
        light: &Light,
        top: Option<Vec3>,
    ) {
        if !self.shown {
            return;
        }
        let engaged = self.held.map(|held| held.grip).or(self.hovered);
        if let Some(top) = top
            && let Some(tip) = light.shadow_of(top)
            && let Some(tip) = view.position(tip)
        {
            let foot = view.position(top.with_y(0.0));
            if let Some(foot) = foot {
                let line = Stroke::new(1.5, WARM.gamma_multiply(0.8));
                painter.extend(egui::Shape::dashed_line(&[foot, tip], line, 6.0, 5.0));
            }
            let radius = if engaged == Some(Grip::Shadow) {
                8.0
            } else {
                6.0
            };
            painter.circle(tip, radius, WARM, Stroke::new(1.5, OUTLINE));
        }

        let place = place(view, light);
        let color = if light.is_up() { WARM } else { Color32::GRAY };
        let toward = (view.rect.center() - place).normalized();
        if place.distance(view.rect.center()) > 80.0 {
            let arrow = Stroke::new(2.0, color.gamma_multiply(0.8));
            painter.arrow(place + toward * 34.0, toward * 24.0, arrow);
        }
        if engaged == Some(Grip::Sun) {
            paint_orbit(painter, view, light);
        }
        if engaged == Some(Grip::Sun) {
            let side = if is_in_front(view, light) {
                "na frente"
            } else {
                "atrás"
            };
            let text = format!("{:.0}° de altura, {side}", light.elevation.to_degrees());
            let at = place + vec2(0.0, 26.0);
            let font = FontId::proportional(12.0);
            let size = painter.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE);
            let area = Align2::CENTER_TOP.anchor_size(at, size.size());
            painter.rect_filled(area.expand(3.0), 3.0, Color32::from_black_alpha(170));
            painter.text(at, Align2::CENTER_TOP, text, font, Color32::WHITE);
        }
    }
}

fn is_in_front(view: Projection, light: &Light) -> bool {
    light.direction().dot(view.camera.forward()) <= 0.0
}

fn orbit(view: Projection) -> f32 {
    let camera = view.camera;
    let size = view.rect.size();
    let share = size.min_elem() / size.y.max(1.0);
    let reach = ORBIT * share * camera.view_height_at(camera.target);
    reach / (1.0 + (reach / camera.distance()).powi(2)).sqrt()
}

fn center(view: Projection, light: &Light) -> Vec3 {
    view.camera.target + light.direction() * orbit(view)
}

fn place(view: Projection, light: &Light) -> Pos2 {
    let place = view.position(center(view, light));
    place.unwrap_or(view.rect.center())
}

fn paint_orbit(painter: &egui::Painter, view: Projection, light: &Light) {
    let (middle, radius) = (view.camera.target, orbit(view));
    let faint = Stroke::new(1.5, WARM.gamma_multiply(0.45));
    let line = |points: Vec<Vec3>| {
        let points = points.into_iter().filter_map(|point| view.position(point));
        painter.line(points.collect(), faint);
    };
    let around = |yaw: f32, elevation: f32| {
        let light = Light {
            yaw,
            elevation,
            ..*light
        };
        middle + light.direction() * radius
    };
    let share = |step: usize| step as f32 / ORBIT_STEPS as f32;
    let steps = || (0..=ORBIT_STEPS).map(share);
    line(steps().map(|t| around(t * TAU, 0.0)).collect());
    line(
        steps()
            .map(|t| around(light.yaw, t * light.elevation))
            .collect(),
    );
    line(vec![middle, around(light.yaw, 0.0)]);
}

fn on_floor(view: Projection, pointer: Pos2) -> Option<Vec3> {
    let ray = view.ray(pointer);
    let distance = -ray.origin.y / ray.direction.y;
    (distance.is_finite() && distance > 0.0)
        .then(|| (ray.origin + ray.direction * distance).with_y(0.0))
}

fn grip_at(view: Projection, light: &Light, top: Option<Vec3>, pointer: Pos2) -> Option<Grip> {
    if place(view, light).distance(pointer) <= GRAB {
        return Some(Grip::Sun);
    }
    let tip = view.position(light.shadow_of(top?)?)?;
    (tip.distance(pointer) <= GRAB).then_some(Grip::Shadow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::camera::OrbitCamera;

    const TOP: Vec3 = Vec3::new(0.0, 1.8, 0.0);

    fn hold(view: Projection, light: &Light, at: Pos2) -> Sun {
        let mut sun = Sun {
            shown: true,
            hovered: grip_at(view, light, Some(TOP), at),
            held: None,
        };
        sun.press(view, light, Some(TOP), at);
        sun
    }

    fn view(camera: &OrbitCamera) -> Projection<'_> {
        Projection {
            camera,
            rect: egui::Rect::from_min_size(Pos2::ZERO, vec2(850.0, 700.0)),
        }
    }

    #[test]
    fn the_sun_follows_the_pointer_sideways_in_front_and_behind() {
        for degrees in [-35f32, 20.0, 160.0, -150.0] {
            let mut camera = OrbitCamera::default();
            camera.yaw = 0.4;
            let view = view(&camera);
            let mut light = Light {
                yaw: degrees.to_radians(),
                ..Light::default()
            };
            let start = place(view, &light);
            let mut sun = hold(view, &light, start);
            assert_eq!(sun.held.map(|held| held.grip), Some(Grip::Sun));
            sun.drag(view, &mut light, Some(TOP), start + vec2(12.0, 0.0));
            assert!(place(view, &light).x > start.x, "{degrees}");
            let height = light.elevation;
            sun.drag(view, &mut light, Some(TOP), start + vec2(12.0, -30.0));
            assert!(light.elevation > height);
        }
    }

    #[test]
    fn the_tip_of_the_shadow_stays_under_the_pointer() {
        let camera = OrbitCamera::default();
        let view = view(&camera);
        let mut light = Light::default();
        let tip = |light: &Light| view.position(light.shadow_of(TOP).unwrap()).unwrap();
        let grab = vec2(4.0, -3.0);
        let start = tip(&light);
        let mut sun = hold(view, &light, start + grab);
        assert_eq!(sun.held.map(|held| held.grip), Some(Grip::Shadow));
        for moved in [vec2(-60.0, 30.0), vec2(-260.0, 60.0), vec2(80.0, 50.0)] {
            sun.drag(view, &mut light, Some(TOP), start + grab + moved);
            let missed = tip(&light).distance(start + moved);
            assert!(missed < 6.0, "{moved:?}: {missed}");
        }
    }

    #[test]
    fn the_sun_never_leaves_the_viewport() {
        let camera = OrbitCamera::default();
        let view = view(&camera);
        for step in 0..200 {
            let light = Light {
                yaw: step as f32,
                elevation: (step as f32 * 0.37).sin() * 1.57,
                ..Light::default()
            };
            assert!(view.rect.shrink(40.0).contains(place(view, &light)));
        }
    }
}
