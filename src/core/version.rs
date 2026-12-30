use glam::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Version {
    #[default]
    Screen,
    Shaded,
    Skeleton,
    Depth,
    Normals,
    Edges,
}

impl Version {
    pub const ALL: [Self; 6] = [
        Self::Screen,
        Self::Shaded,
        Self::Skeleton,
        Self::Depth,
        Self::Normals,
        Self::Edges,
    ];

    pub fn background(self) -> Option<Vec3> {
        match self {
            Self::Screen | Self::Shaded => None,
            Self::Skeleton | Self::Depth | Self::Edges => Some(Vec3::ZERO),
            Self::Normals => Some(Vec3::new(128.0, 128.0, 255.0).map(|byte| linear(byte / 255.0))),
        }
    }
}

pub fn linear(encoded: f32) -> f32 {
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}
