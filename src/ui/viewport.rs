use std::rc::Rc;

use eframe::egui::{self, emath::GuiRounding};
use eframe::egui_wgpu::RenderState;
use glam::{UVec2, Vec2, Vec3};

use crate::core::camera::OrbitCamera;
use crate::core::picking::Ray;
use crate::export::Image;
use crate::mannequin::Body;
use crate::render::{Framing, RenderTarget, Scene, SceneRenderer};
use crate::shapes::Model;

pub struct Viewport {
    renderer: SceneRenderer,
    bodies: Vec<Rc<Body>>,
    models: Vec<Rc<Model>>,
    shown: Option<Shown>,
    outdated: bool,
    render_count: u64,
}

struct Shown {
    target: RenderTarget,
    texture: egui::TextureId,
    scene: Scene,
}

impl Viewport {
    pub fn new(render_state: &RenderState, body: &Rc<Body>) -> Self {
        Self {
            renderer: SceneRenderer::new(
                render_state.device.clone(),
                render_state.queue.clone(),
                &body.parts,
            ),
            bodies: vec![body.clone()],
            models: Vec::new(),
            shown: None,
            outdated: false,
            render_count: 0,
        }
    }

    pub fn update_shapes(&mut self, bodies: &[Rc<Body>]) {
        for (index, body) in bodies.iter().enumerate() {
            match self.bodies.get_mut(index) {
                Some(drawn) if Rc::ptr_eq(drawn, body) => continue,
                Some(drawn) => *drawn = body.clone(),
                None => self.bodies.push(body.clone()),
            }
            self.renderer.update_shape(index, &body.parts);
            self.outdated = true;
        }
    }

    pub fn update_items(&mut self, models: &[Rc<Model>]) {
        for (index, model) in models.iter().enumerate() {
            match self.models.get_mut(index) {
                Some(drawn) if Rc::ptr_eq(drawn, model) => continue,
                Some(drawn) => *drawn = model.clone(),
                None => self.models.push(model.clone()),
            }
            self.renderer.update_item(index, &model.mesh);
            self.outdated = true;
        }
    }

    pub fn render_count(&self) -> u64 {
        self.render_count
    }

    pub fn export(
        &self,
        scene: &Scene,
        framing: Framing,
        size: UVec2,
        background: Option<Vec3>,
    ) -> Result<Image, String> {
        self.renderer.export(scene, framing, size, background)
    }

    pub fn allocate(ui: &mut egui::Ui) -> egui::Response {
        let rect = ui.max_rect().round_to_pixels(ui.pixels_per_point());
        ui.allocate_rect(rect, egui::Sense::click_and_drag())
    }

    pub fn paint(
        &mut self,
        ui: &egui::Ui,
        render_state: &RenderState,
        rect: egui::Rect,
        scene: &Scene,
    ) {
        let size = rect.size() * ui.pixels_per_point();
        let size = UVec2::new(size.x.round() as u32, size.y.round() as u32);
        let texture = self.update(render_state, size, scene);
        let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter()
            .image(texture, rect, full, egui::Color32::WHITE);
    }

    fn update(
        &mut self,
        render_state: &RenderState,
        size: UVec2,
        scene: &Scene,
    ) -> egui::TextureId {
        let size = self.renderer.supported_size(size);
        let previous = self.shown.take();
        let shown = match previous {
            Some(shown)
                if shown.target.size() == size && shown.scene == *scene && !self.outdated =>
            {
                shown
            }
            previous => {
                let (target, texture) = match previous {
                    Some(shown) if shown.target.size() == size => (shown.target, shown.texture),
                    previous => {
                        let target = self.renderer.create_target(size);
                        let id = previous.map(|shown| shown.texture);
                        let texture = register(render_state, &target, id);
                        (target, texture)
                    }
                };
                self.renderer.render(&target, scene);
                self.render_count += 1;
                self.outdated = false;
                Shown {
                    target,
                    texture,
                    scene: scene.clone(),
                }
            }
        };
        self.shown.insert(shown).texture
    }
}

fn register(
    render_state: &RenderState,
    target: &RenderTarget,
    id: Option<egui::TextureId>,
) -> egui::TextureId {
    let filter = wgpu::FilterMode::Linear;
    let view = target.output_view();
    let mut renderer = render_state.renderer.write();
    match id {
        Some(id) => {
            renderer.update_egui_texture_from_wgpu_texture(&render_state.device, &view, filter, id);
            id
        }
        None => renderer.register_native_texture(&render_state.device, &view, filter),
    }
}

#[derive(Clone, Copy)]
pub struct Projection<'a> {
    pub camera: &'a OrbitCamera,
    pub rect: egui::Rect,
}

impl Projection<'_> {
    pub fn screen(&self, position: egui::Pos2) -> Vec2 {
        let offset = position - self.rect.center();
        Vec2::new(
            2.0 * offset.x / self.rect.width(),
            -2.0 * offset.y / self.rect.height(),
        )
    }

    pub fn ray(&self, position: egui::Pos2) -> Ray {
        self.camera
            .ray(self.screen(position), self.rect.aspect_ratio())
    }

    pub fn position(&self, point: Vec3) -> Option<egui::Pos2> {
        let screen = self.camera.project(point, self.rect.aspect_ratio())?;
        Some(self.place(screen))
    }

    pub fn place(&self, screen: Vec2) -> egui::Pos2 {
        let offset = egui::vec2(
            screen.x * self.rect.width() / 2.0,
            -screen.y * self.rect.height() / 2.0,
        );
        self.rect.center() + offset
    }

    pub fn world_size(&self, points: f32, at: Vec3) -> f32 {
        points * self.camera.view_height_at(at) / self.rect.height().max(1.0)
    }
}

pub fn wants_to_pan(ui: &egui::Ui) -> bool {
    let typing = ui.memory(|memory| memory.focused().is_some());
    ui.input(|input| input.modifiers.shift || (!typing && input.key_down(egui::Key::Space)))
}

pub fn camera_keys(ui: &egui::Ui, camera: &mut OrbitCamera) {
    use egui::Key;
    const SPEED: f32 = 0.6;
    if ui.memory(|memory| memory.focused().is_some()) {
        return;
    }
    let (direction, seconds) = ui.input(|input| {
        let axis = |less: Key, more: Key| {
            f32::from(u8::from(input.key_down(more))) - f32::from(u8::from(input.key_down(less)))
        };
        let direction = Vec2::new(
            axis(Key::ArrowLeft, Key::ArrowRight),
            axis(Key::ArrowDown, Key::ArrowUp),
        );
        let direction = if input.modifiers.is_none() {
            direction
        } else {
            Vec2::ZERO
        };
        (direction, input.stable_dt.min(0.05))
    });
    if direction != Vec2::ZERO {
        camera.travel(direction * SPEED * seconds);
        ui.ctx().request_repaint();
    }
}

pub fn camera_gestures(
    ui: &egui::Ui,
    response: &egui::Response,
    camera: &mut OrbitCamera,
    posing: bool,
) {
    let drag = response.drag_delta() / response.rect.height().max(1.0);
    let drag = Vec2::new(drag.x, drag.y);
    let primary = response.dragged_by(egui::PointerButton::Primary);
    if drag != Vec2::ZERO && !(posing && primary) {
        if wants_to_pan(ui) || response.dragged_by(egui::PointerButton::Middle) {
            camera.pan(drag);
        } else {
            camera.orbit(drag);
        }
    }

    if response.contains_pointer() && !posing {
        let factor =
            ui.input(|input| (input.smooth_scroll_delta().y * 0.002).exp() * input.zoom_delta());
        if factor != 1.0
            && let Some(position) = response.hover_pos()
        {
            let screen = Projection {
                camera,
                rect: response.rect,
            }
            .screen(position);
            camera.zoom_at(factor, screen, response.rect.aspect_ratio());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn run(camera: &mut OrbitCamera, frames: Vec<Vec<egui::Event>>) -> Duration {
        let ctx = egui::Context::default();
        let mut delay = Duration::ZERO;
        for (index, events) in frames.into_iter().enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(400.0, 200.0),
                )),
                time: Some(index as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let response = Viewport::allocate(ui);
                camera_keys(ui, camera);
                camera_gestures(ui, &response, camera, false);
            });
            delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            output.textures_delta.clear();
        }
        delay
    }

    fn moved(x: f32, y: f32) -> egui::Event {
        egui::Event::PointerMoved(egui::pos2(x, y))
    }

    fn button(button: egui::PointerButton, x: f32, y: f32, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: egui::pos2(x, y),
            button,
            pressed,
            modifiers: Default::default(),
        }
    }

    fn drag(with: egui::PointerButton) -> Vec<Vec<egui::Event>> {
        vec![
            vec![moved(100.0, 100.0)],
            vec![button(with, 100.0, 100.0, true)],
            vec![moved(120.0, 100.0)],
            vec![button(with, 120.0, 100.0, false)],
        ]
    }

    #[test]
    fn left_drag_orbits() {
        let mut camera = OrbitCamera::default();
        run(&mut camera, drag(egui::PointerButton::Primary));
        let mut expected = OrbitCamera::default();
        expected.orbit(Vec2::new(20.0 / 200.0, 0.0));
        assert!((camera.yaw - expected.yaw).abs() < 1e-4);
        assert_eq!(camera.target, expected.target);
    }

    fn key(key: egui::Key, pressed: bool) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn holding_an_arrow_travels_until_it_is_released() {
        let start = OrbitCamera::default();
        let mut camera = start;
        let mut frames = vec![vec![key(egui::Key::ArrowUp, true)]];
        frames.resize(30, vec![]);
        let delay = run(&mut camera, frames.clone());
        assert!(camera.target.y > start.target.y + 0.3);
        assert_eq!(delay, Duration::ZERO, "a tecla presa pede mais quadros");

        frames.push(vec![key(egui::Key::ArrowUp, false)]);
        frames.resize(60, vec![]);
        assert_eq!(run(&mut camera, frames), Duration::MAX);
    }

    #[test]
    fn middle_drag_pans() {
        let mut camera = OrbitCamera::default();
        run(&mut camera, drag(egui::PointerButton::Middle));
        assert_eq!(camera.yaw, OrbitCamera::default().yaw);
        assert_ne!(camera.target, OrbitCamera::default().target);
    }

    #[test]
    fn wheel_zooms_and_then_the_app_goes_idle() {
        let mut camera = OrbitCamera::default();
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Default::default(),
        };
        let mut frames = vec![vec![moved(100.0, 100.0)], vec![wheel]];
        frames.resize(120, vec![]);
        let delay = run(&mut camera, frames);
        assert!(camera.distance() < OrbitCamera::default().distance());
        assert_eq!(
            delay,
            Duration::MAX,
            "o egui não deveria pedir mais quadros"
        );
    }
}
