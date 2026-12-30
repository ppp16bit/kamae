use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::camera::rh::{proj::directx, view};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::picking::Ray;
use crate::core::skeleton::Skeleton;

pub const MIN_FOV: f32 = 10.0 * PI / 180.0;
pub const MAX_FOV: f32 = 100.0 * PI / 180.0;

const MAX_PITCH: f32 = FRAC_PI_2 - 0.01;

const MIN_VIEW_HEIGHT: f32 = 0.05;
const MAX_VIEW_HEIGHT: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    view_height: f32,
    fov: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 0.9, 0.0),
            yaw: 30f32.to_radians(),
            pitch: 12f32.to_radians(),
            view_height: 2.3,
            fov: 35f32.to_radians(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Front,
    ThreeQuarter,
    Side,
    Back,
}

impl OrbitCamera {
    pub fn look_from(&mut self, view: View) {
        let standard = Self::default();
        let (yaw, pitch) = match view {
            View::Front => (0.0, 0.0),
            View::ThreeQuarter => (standard.yaw, standard.pitch),
            View::Side => (FRAC_PI_2, 0.0),
            View::Back => (PI, 0.0),
        };
        let away = (self.yaw - yaw + PI).rem_euclid(TAU) - PI;
        let already_there = away.abs() < 1e-3 && (self.pitch - pitch).abs() < 1e-3;
        self.yaw = if already_there { -yaw } else { yaw }.rem_euclid(TAU);
        self.pitch = pitch;
    }

    pub fn framing(height: f32) -> Self {
        let standard = Self::default();
        let scale = height / Skeleton::default().standing_height();
        Self {
            target: standard.target * scale,
            view_height: standard.view_height * scale,
            ..standard
        }
    }

    pub fn limited(self) -> Self {
        Self {
            yaw: self.yaw.rem_euclid(TAU),
            pitch: self.pitch.clamp(-MAX_PITCH, MAX_PITCH),
            view_height: self.view_height.clamp(MIN_VIEW_HEIGHT, MAX_VIEW_HEIGHT),
            fov: self.fov.clamp(MIN_FOV, MAX_FOV),
            ..self
        }
    }

    pub fn fov(&self) -> f32 {
        self.fov
    }

    pub fn set_fov(&mut self, fov: f32) {
        self.fov = fov.clamp(MIN_FOV, MAX_FOV);
    }

    pub fn distance(&self) -> f32 {
        self.view_height / (2.0 * (self.fov / 2.0).tan())
    }

    pub fn eye(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        self.target
            + self.distance() * Vec3::new(sin_yaw * cos_pitch, sin_pitch, cos_yaw * cos_pitch)
    }

    pub fn orbit(&mut self, drag: Vec2) {
        self.yaw = (self.yaw - drag.x * PI).rem_euclid(TAU);
        self.pitch = (self.pitch + drag.y * PI).clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn pan(&mut self, drag: Vec2) {
        let (right, up) = self.sides();
        self.target += (up * drag.y - right * drag.x) * self.view_height;
    }

    pub fn zoom(&mut self, factor: f32) {
        self.view_height = (self.view_height / factor).clamp(MIN_VIEW_HEIGHT, MAX_VIEW_HEIGHT);
    }

    pub fn zoom_at(&mut self, factor: f32, screen: Vec2, aspect: f32) {
        let before = self.view_height;
        self.zoom(factor);
        let (right, up) = self.sides();
        let reach = (before - self.view_height) / 2.0;
        self.target += (right * screen.x * aspect + up * screen.y) * reach;
    }

    pub fn travel(&mut self, amount: Vec2) {
        let (right, _) = self.sides();
        self.target += (right * amount.x + Vec3::Y * amount.y) * self.view_height;
    }

    pub fn frame(&mut self, points: &[Vec3], room: Vec2) {
        const FILL: f32 = 0.86;
        let min = points.iter().copied().fold(Vec3::MAX, Vec3::min);
        let max = points.iter().copied().fold(Vec3::MIN, Vec3::max);
        if points.is_empty() || room.min_element() <= 0.0 {
            return;
        }
        self.target = min.midpoint(max);
        self.view_height = max.distance(min).max(MIN_VIEW_HEIGHT) * 2.0;
        let (right, up) = self.sides();
        for _ in 0..8 {
            let seen = points.iter().filter_map(|point| self.project(*point, 1.0));
            let (low, high) = seen.fold((Vec2::MAX, Vec2::MIN), |(low, high), point| {
                (low.min(point), high.max(point))
            });
            let middle = low.midpoint(high) * self.view_height / 2.0;
            self.target += right * middle.x + up * middle.y;
            let filled = ((high - low) / 2.0 / room).max_element();
            self.view_height =
                (self.view_height * filled / FILL).clamp(MIN_VIEW_HEIGHT, MAX_VIEW_HEIGHT);
        }
    }

    pub fn sides(&self) -> (Vec3, Vec3) {
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        (right, right.cross(self.forward()))
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let distance = self.distance();
        let near = (distance * 0.02).max(0.005);
        let far = distance + 100.0;
        directx::perspective(self.fov, aspect, near, far)
            * view::look_at_mat4(self.eye(), self.target, Vec3::Y)
    }
}

impl OrbitCamera {
    pub fn forward(&self) -> Vec3 {
        (self.target - self.eye()).normalize()
    }

    pub fn ray(&self, screen: Vec2, aspect: f32) -> Ray {
        let forward = self.forward();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let half_height = (self.fov / 2.0).tan();
        let offset = right * screen.x * aspect * half_height + up * screen.y * half_height;
        Ray {
            origin: self.eye(),
            direction: (forward + offset).normalize(),
        }
    }

    pub fn project(&self, point: Vec3, aspect: f32) -> Option<Vec2> {
        let clip = self.view_projection(aspect) * point.extend(1.0);
        (clip.w > 0.0).then(|| clip.truncate().truncate() / clip.w)
    }

    pub fn view_height_at(&self, point: Vec3) -> f32 {
        let depth = (point - self.eye()).dot(self.forward());
        2.0 * depth.max(0.0) * (self.fov / 2.0).tan()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(camera: &OrbitCamera, point: Vec3) -> Vec3 {
        camera.view_projection(1.0).project_point3(point)
    }

    fn front() -> OrbitCamera {
        OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..Default::default()
        }
    }

    #[test]
    fn target_is_at_the_center() {
        let camera = OrbitCamera::default();
        let p = project(&camera, camera.target);
        assert!(p.truncate().length() < 1e-5, "{p}");
        assert!((0.0..1.0).contains(&p.z), "{p}");
    }

    #[test]
    fn front_view_axes() {
        let camera = front();
        assert!(camera.eye().z > camera.target.z);
        assert!(project(&camera, camera.target + Vec3::X * 0.1).x > 0.0);
        assert!(project(&camera, camera.target + Vec3::Y * 0.1).y > 0.0);
        let near = project(&camera, camera.target + Vec3::Z * 0.1).z;
        assert!(near < project(&camera, camera.target).z);
    }

    #[test]
    fn view_height_spans_the_viewport() {
        let camera = front();
        let top = camera.target + Vec3::Y * camera.view_height / 2.0;
        assert!((project(&camera, top).y - 1.0).abs() < 1e-4);
    }

    #[test]
    fn fov_changes_perspective_but_not_size() {
        let mut camera = front();
        let at_target = camera.target + Vec3::Y * 0.5;
        let closer = at_target + Vec3::Z * 0.3;
        let before = (project(&camera, at_target).y, project(&camera, closer).y);
        camera.set_fov(80f32.to_radians());
        let after = (project(&camera, at_target).y, project(&camera, closer).y);
        assert!((before.0 - after.0).abs() < 1e-4);
        assert!(
            after.1 > before.1 + 0.05,
            "o escorço deveria aumentar: {before:?} {after:?}"
        );
    }

    #[test]
    fn fov_is_clamped() {
        let mut camera = front();
        camera.set_fov(0.0);
        assert_eq!(camera.fov(), MIN_FOV);
        camera.set_fov(PI);
        assert_eq!(camera.fov(), MAX_FOV);
    }

    #[test]
    fn orbit_keeps_distance_and_stays_finite_at_the_poles() {
        let mut camera = OrbitCamera::default();
        let distance = camera.distance();
        for step in [
            Vec2::new(0.3, 0.2),
            Vec2::new(-5.0, 9.0),
            Vec2::new(0.1, -40.0),
        ] {
            camera.orbit(step);
            assert!((camera.eye().distance(camera.target) - distance).abs() < 1e-3);
            assert!(camera.view_projection(1.5).is_finite());
            assert!(camera.pitch.abs() < FRAC_PI_2);
        }
    }

    #[test]
    fn dragging_right_turns_the_model_right() {
        let mut camera = front();
        let nose = camera.target + Vec3::Z * 0.2;
        camera.orbit(Vec2::new(0.1, 0.0));
        assert!(project(&camera, nose).x > 0.0);
    }

    #[test]
    fn pan_follows_the_cursor() {
        for (yaw, pitch) in [(0.0, 0.0), (1.0, 0.7), (4.0, -1.2)] {
            let mut camera = OrbitCamera {
                yaw,
                pitch,
                ..Default::default()
            };
            let grabbed = camera.target;
            camera.pan(Vec2::new(0.1, 0.2));
            let p = project(&camera, grabbed);
            assert!((p.x - 0.2).abs() < 1e-3 && (p.y + 0.4).abs() < 1e-3, "{p}");
        }
    }

    #[test]
    fn rays_pass_through_the_projected_point() {
        let camera = OrbitCamera::default();
        for point in [Vec3::new(0.3, 1.4, 0.2), Vec3::new(-0.5, 0.1, -0.3)] {
            let screen = camera.project(point, 1.6).unwrap();
            assert!(camera.ray(screen, 1.6).distance(point) < 1e-4);
        }
        assert!(camera.project(camera.eye() * 2.0, 1.6).is_none());
    }

    #[test]
    fn views_face_the_figure_and_repeating_shows_the_other_side() {
        let mut camera = OrbitCamera::default();
        camera.zoom(1.5);
        camera.pan(Vec2::new(0.1, 0.2));
        let start = camera;
        for (view, direction) in [
            (View::Front, Vec3::NEG_Z),
            (View::Side, Vec3::NEG_X),
            (View::Back, Vec3::Z),
        ] {
            camera.orbit(Vec2::new(0.21, 0.13));
            camera.look_from(view);
            assert!(camera.forward().distance(direction) < 1e-5, "{view:?}");
        }
        for view in [View::Side, View::ThreeQuarter] {
            camera.look_from(view);
            let first = camera.forward();
            camera.look_from(view);
            let flipped = first * Vec3::new(-1.0, 1.0, 1.0);
            assert!(camera.forward().distance(flipped) < 1e-5, "{view:?}");
            camera.look_from(view);
            assert!(camera.forward().distance(first) < 1e-5, "{view:?}");
        }
        assert_eq!(camera.target, start.target);
        assert_eq!(camera.view_height, start.view_height);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let mut camera = OrbitCamera::default();
        let cursor = Vec2::new(0.4, -0.6);
        let ray = camera.ray(cursor, 1.5);
        let depth = (camera.target - ray.origin).dot(camera.forward());
        let point = ray.at(depth / ray.direction.dot(camera.forward()));
        camera.zoom_at(3.0, cursor, 1.5);
        assert!(camera.project(point, 1.5).unwrap().distance(cursor) < 1e-3);
    }

    #[test]
    fn framing_fills_the_room_from_any_angle() {
        let sizes = [Vec3::new(0.5, 1.8, 0.3), Vec3::new(0.1, 0.05, 0.25)];
        for (size, center) in sizes.into_iter().zip([Vec3::Y, Vec3::new(0.3, 0.1, -0.2)]) {
            let corners: Vec<Vec3> = (0..8)
                .map(|corner| {
                    let side = |bit: i32| if corner & bit == 0 { -0.5 } else { 0.5 };
                    center + size * Vec3::new(side(1), side(2), side(4))
                })
                .collect();
            for (yaw, pitch, fov) in [(0.0, 0.0, 0.6), (0.9, 0.7, 1.7), (3.0, -1.2, 0.2)] {
                let mut camera = OrbitCamera {
                    yaw,
                    pitch,
                    fov,
                    ..OrbitCamera::default()
                };
                let room = Vec2::new(0.7, 0.95);
                camera.frame(&corners, room);
                let filled = corners
                    .iter()
                    .map(|corner| (camera.project(*corner, 1.0).unwrap() / room).abs())
                    .fold(0.0_f32, |most, share| most.max(share.max_element()));
                assert!((0.82..0.92).contains(&filled), "{size} {yaw}: {filled}");
                assert_eq!((camera.yaw, camera.pitch, camera.fov), (yaw, pitch, fov));
            }
        }
    }

    #[test]
    fn traveling_up_moves_only_the_height() {
        let mut camera = OrbitCamera::default();
        let start = camera;
        camera.travel(Vec2::new(0.0, 0.1));
        let moved = camera.target - start.target;
        assert!(moved.distance(Vec3::Y * 0.1 * start.view_height) < 1e-5);
        assert_eq!(camera.pitch, start.pitch);
    }

    #[test]
    fn zoom_is_reversible_and_clamped() {
        let mut camera = OrbitCamera::default();
        let start = camera.distance();
        camera.zoom(2.0);
        assert!((camera.distance() - start / 2.0).abs() < 1e-4);
        camera.zoom(0.5);
        assert!((camera.distance() - start).abs() < 1e-4);
        camera.zoom(1e9);
        assert!(camera.distance() > 0.0 && camera.view_projection(1.0).is_finite());
        camera.zoom(1e-12);
        assert!(camera.view_projection(1.0).is_finite());
    }
}
