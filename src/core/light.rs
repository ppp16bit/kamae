use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

pub const LONGEST_SHADOW: f32 = 0.15;
const TURN: f32 = 3.6;
const WIDEST_SUN: f32 = 0.15;
const FLOOR_SHADE: f32 = 0.7;
const BODY_SHADE: f32 = 1.6;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Light {
    pub yaw: f32,
    pub elevation: f32,
    pub fill: f32,
    pub strength: f32,
    pub softness: f32,
    pub on_body: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            yaw: (-35f32).to_radians(),
            elevation: 45f32.to_radians(),
            fill: 1.0,
            strength: 0.5,
            softness: 0.0,
            on_body: true,
        }
    }
}

impl Light {
    pub fn direction(&self) -> Vec3 {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_elevation, cos_elevation) = self.elevation.sin_cos();
        Vec3::new(
            sin_yaw * cos_elevation,
            sin_elevation,
            cos_yaw * cos_elevation,
        )
    }

    pub fn is_up(&self) -> bool {
        self.direction().y > 0.0
    }

    pub fn slope(&self) -> Vec3 {
        let direction = self.direction();
        direction / direction.y.max(LONGEST_SHADOW)
    }

    pub fn casting(&self) -> Vec3 {
        if self.is_up() {
            self.slope().with_y(1.0).normalize()
        } else {
            self.direction()
        }
    }

    pub fn shadow_of(&self, point: Vec3) -> Option<Vec3> {
        let fallen = point - self.slope() * point.y;
        self.is_up().then(|| fallen.with_y(0.0))
    }

    pub fn aim_shadow(&mut self, of: Vec3, at: Vec3) {
        let back = of - at;
        let away = Vec2::new(back.x, back.z);
        if away.length() > 1e-3 {
            self.yaw = away.x.atan2(away.y);
        }
        let lowest = LONGEST_SHADOW.asin();
        self.elevation = of.y.atan2(away.length()).clamp(lowest, FRAC_PI_2);
    }

    pub fn aim(&mut self, yaw: f32, elevation: f32) {
        self.turn_to(yaw);
        self.elevation = elevation;
    }

    pub fn go_around(&mut self, drag: Vec2) {
        self.turn_to(self.yaw + drag.x * TURN);
        self.elevation = (self.elevation + drag.y * TURN).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    fn turn_to(&mut self, yaw: f32) {
        self.yaw = (yaw + PI).rem_euclid(TAU) - PI;
    }

    pub fn spread(&self) -> f32 {
        self.softness * WIDEST_SUN
    }

    pub fn on_floor(&self) -> f32 {
        self.strength * FLOOR_SHADE
    }

    pub fn on_bodies(&self) -> f32 {
        if self.on_body {
            (self.strength * BODY_SHADE).min(1.0)
        } else {
            0.0
        }
    }

    pub fn limited(self) -> Self {
        let normal = Self::default();
        let sound = |value: f32, normal: f32, low: f32, high: f32| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                normal
            }
        };
        Self {
            yaw: sound(self.yaw, normal.yaw, -PI, PI),
            elevation: sound(self.elevation, normal.elevation, -FRAC_PI_2, FRAC_PI_2),
            fill: sound(self.fill, normal.fill, 0.0, 2.0),
            strength: sound(self.strength, normal.strength, 0.0, 1.0),
            softness: sound(self.softness, normal.softness, 0.0, 1.0),
            on_body: self.on_body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(yaw: f32, elevation: f32) -> Light {
        Light {
            yaw: yaw.to_radians(),
            elevation: elevation.to_radians(),
            ..Light::default()
        }
    }

    #[test]
    fn direction_follows_the_angles() {
        assert!(light(0.0, 0.0).direction().distance(Vec3::Z) < 1e-6);
        assert!(light(90.0, 0.0).direction().distance(Vec3::X) < 1e-6);
        assert!(light(123.0, 90.0).direction().distance(Vec3::Y) < 1e-6);
        assert!(Light::default().direction().is_normalized());
    }

    #[test]
    fn aiming_puts_the_shadow_exactly_where_it_was_asked() {
        let head = Vec3::new(0.2, 1.8, -0.1);
        for at in [
            Vec3::new(1.0, 0.0, 0.5),
            Vec3::new(-3.0, 0.0, -2.0),
            Vec3::new(0.25, 0.0, -0.1),
        ] {
            let mut sun = Light::default();
            sun.aim_shadow(head, at);
            assert!(sun.shadow_of(head).unwrap().distance(at) < 1e-3, "{at}");
        }
        let mut sun = Light::default();
        sun.aim_shadow(head, Vec3::new(90.0, 0.0, 0.0));
        let farthest = sun.shadow_of(head).unwrap();
        assert!((10.0..14.0).contains(&farthest.x), "{farthest}");
    }

    #[test]
    fn a_lower_sun_makes_longer_shadows_and_none_below_the_horizon() {
        let head = Vec3::Y * 1.8;
        let length = |elevation| light(0.0, elevation).shadow_of(head).map(Vec3::length);
        assert!(length(20.0) > length(45.0) && length(45.0) > length(80.0));
        assert_eq!(length(-5.0), None);
        assert!(length(1.0).unwrap() < 13.0);
    }

    #[test]
    fn the_sun_goes_around_and_stops_at_the_top() {
        let mut sun = light(170.0, 60.0);
        sun.go_around(Vec2::new(20f32.to_radians() / TURN, 2.0));
        assert!((sun.yaw.to_degrees() + 170.0).abs() < 1e-3);
        assert_eq!(sun.elevation, FRAC_PI_2);
    }

    #[test]
    fn unsound_values_from_a_file_become_usable() {
        let sun = Light {
            yaw: f32::NAN,
            strength: 9.0,
            softness: -1.0,
            ..Light::default()
        };
        let sun = sun.limited();
        assert_eq!(sun.yaw, Light::default().yaw);
        assert_eq!((sun.strength, sun.softness), (1.0, 0.0));
    }
}
