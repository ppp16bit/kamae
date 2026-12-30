use serde::{Deserialize, Serialize};

pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Size {
    pub length: f32,
    pub width: f32,
}

impl Default for Size {
    fn default() -> Self {
        Self {
            length: 1.0,
            width: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Proportions {
    pub head: Size,
    pub torso: Size,
    pub shoulders: Size,
    pub hips: Size,
    pub arms: Size,
    pub hands: Size,
    pub legs: Size,
    pub feet: Size,
}

impl Proportions {
    pub fn regions_mut(&mut self) -> [&mut Size; 8] {
        [
            &mut self.head,
            &mut self.torso,
            &mut self.shoulders,
            &mut self.hips,
            &mut self.arms,
            &mut self.hands,
            &mut self.legs,
            &mut self.feet,
        ]
    }

    pub fn limited(mut self) -> Self {
        for size in self.regions_mut() {
            size.length = size.length.clamp(MIN_SCALE, MAX_SCALE);
            size.width = size.width.clamp(MIN_SCALE, MAX_SCALE);
        }
        self
    }
}
