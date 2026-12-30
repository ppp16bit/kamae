use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::hold::Hold;

pub const LEAST_SIZE: f32 = 0.01;
pub const MOST_SIZE: f32 = 5.0;
pub const FARTHEST: f32 = 10.0;
const COLOR: Vec3 = Vec3::new(0.27, 0.36, 0.46);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Box,
    Sphere,
    Cylinder,
    Cone,
    Pyramid,
    Ramp,
    Ring,
}

impl Shape {
    pub const ALL: [Self; 7] = [
        Self::Box,
        Self::Sphere,
        Self::Cylinder,
        Self::Cone,
        Self::Pyramid,
        Self::Ramp,
        Self::Ring,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "Caixa",
            Self::Sphere => "Esfera",
            Self::Cylinder => "Cilindro",
            Self::Cone => "Cone",
            Self::Pyramid => "Pirâmide",
            Self::Ramp => "Rampa",
            Self::Ring => "Anel",
        }
    }

    fn size(self) -> Vec3 {
        match self {
            Self::Box => Vec3::splat(0.40),
            Self::Sphere => Vec3::splat(0.40),
            Self::Cylinder => Vec3::new(0.30, 0.50, 0.30),
            Self::Cone => Vec3::new(0.35, 0.50, 0.35),
            Self::Pyramid => Vec3::new(0.45, 0.40, 0.45),
            Self::Ramp => Vec3::new(0.50, 0.30, 0.80),
            Self::Ring => Vec3::new(0.50, 0.10, 0.50),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    pub shape: Shape,
    pub position: Vec3,
    #[serde(default)]
    pub rotation: Quat,
    pub size: Vec3,
    #[serde(default = "default_color")]
    pub color: Vec3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<Hold>,
}

fn default_color() -> Vec3 {
    COLOR
}

impl Prop {
    pub fn new(shape: Shape) -> Self {
        let size = shape.size();
        Self {
            shape,
            position: Vec3::Y * size.y / 2.0,
            rotation: Quat::IDENTITY,
            size,
            color: COLOR,
            hold: None,
        }
    }

    pub fn place(&self) -> Affine3A {
        Affine3A::from_rotation_translation(self.rotation, self.position)
    }

    pub fn scale(&self) -> Vec3 {
        self.size
    }

    pub fn direction(&self, axis: usize) -> Vec3 {
        self.rotation * Vec3::AXES[axis]
    }

    pub fn title(&self) -> String {
        self.shape.name().to_owned()
    }

    pub fn limited(self, figures: usize) -> Option<Self> {
        let is_sound = self.position.is_finite()
            && self.size.is_finite()
            && self.color.is_finite()
            && self.rotation.is_finite()
            && self.rotation.length() > 0.5
            && self.hold.is_none_or(|hold| hold.limited(figures).is_some());
        is_sound.then(|| Self {
            position: self.position.clamp_length_max(2.0 * FARTHEST),
            rotation: self.rotation.normalize(),
            size: limited_size(self.size),
            color: self.color.clamp(Vec3::ZERO, Vec3::ONE),
            shape: self.shape,
            hold: self.hold.and_then(|hold| hold.limited(figures)),
        })
    }
}

pub fn limited_size(size: Vec3) -> Vec3 {
    size.clamp(Vec3::splat(LEAST_SIZE), Vec3::splat(MOST_SIZE))
}
