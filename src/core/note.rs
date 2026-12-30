use std::f32::consts::FRAC_PI_2;

use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::camera::OrbitCamera;
use crate::core::diagram::INK;
use crate::core::prop::FARTHEST;
use crate::core::skeleton::Bone;

pub const MOST_LETTERS: usize = 240;
pub const LETTER: f32 = 0.04;
pub const LEAST_LETTER: f32 = 0.003;
pub const MOST_LETTER: f32 = 0.5;
const SHARE: f32 = 0.038;
const STEEP: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thing {
    Body { figure: usize, bone: Bone },
    Prop(usize),
    Floor,
}

impl Thing {
    pub fn without_figure(self, gone: usize) -> Option<Self> {
        match self {
            Self::Body { figure, .. } if figure == gone => None,
            Self::Body { figure, bone } => Some(Self::Body {
                figure: figure - usize::from(figure > gone),
                bone,
            }),
            other => Some(other),
        }
    }

    pub fn without_prop(self, gone: usize) -> Option<Self> {
        match self {
            Self::Prop(index) if index == gone => None,
            Self::Prop(index) => Some(Self::Prop(index - usize::from(index > gone))),
            other => Some(other),
        }
    }

    fn exists(self, figures: usize, props: usize) -> bool {
        match self {
            Self::Body { figure, .. } => figure < figures,
            Self::Prop(index) => index < props,
            Self::Floor => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub thing: Thing,
    pub point: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub point: Vec3,
    pub turn: Quat,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    World(Vec3),
    Pinned { pin: Pin, offset: Vec3 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub text: String,
    pub place: Place,
    #[serde(default)]
    pub rotation: Quat,
    #[serde(default = "standard_letter")]
    pub letter: f32,
    #[serde(default = "standard_color")]
    pub color: Vec3,
    #[serde(default = "with_outline")]
    pub outline: bool,
}

fn standard_letter() -> f32 {
    LETTER
}

fn standard_color() -> Vec3 {
    INK
}

fn with_outline() -> bool {
    true
}

impl Note {
    pub fn new(place: Place) -> Self {
        Self {
            text: String::new(),
            place,
            rotation: Quat::IDENTITY,
            letter: LETTER,
            color: INK,
            outline: true,
        }
    }

    pub fn title(&self) -> String {
        match self.text.split_whitespace().collect::<Vec<_>>().join(" ") {
            text if text.is_empty() => "Nota".to_owned(),
            text => text,
        }
    }

    pub fn pin(&self) -> Option<Pin> {
        match self.place {
            Place::World(_) => None,
            Place::Pinned { pin, .. } => Some(pin),
        }
    }

    pub fn plate(&self, spot: Option<Spot>) -> Option<(Vec3, Quat)> {
        match self.place {
            Place::World(point) => Some((point, self.rotation)),
            Place::Pinned { offset, .. } => {
                let Spot { point, turn } = spot?;
                Some((point + turn * offset, turn * self.rotation))
            }
        }
    }

    pub fn put(&mut self, pinned: Option<(Pin, Spot)>, center: Vec3, rotation: Quat) {
        (self.place, self.rotation) = match pinned {
            Some((pin, Spot { point, turn })) => {
                let back = turn.inverse();
                let offset = back * (center - point);
                let rotation = (back * rotation).normalize();
                (Place::Pinned { pin, offset }, rotation)
            }
            None => (Place::World(center), rotation),
        };
    }

    pub fn move_by(&mut self, step: Vec3) {
        match &mut self.place {
            Place::World(point) | Place::Pinned { offset: point, .. } => {
                *point = (*point + step).clamp_length_max(2.0 * FARTHEST);
            }
        }
    }

    pub fn follow(&self, keep: impl FnOnce(Thing) -> Option<Thing>) -> Option<Self> {
        let place = match self.place {
            Place::Pinned { pin, offset } => Place::Pinned {
                pin: Pin {
                    thing: keep(pin.thing)?,
                    ..pin
                },
                offset,
            },
            world => world,
        };
        Some(Self {
            place,
            ..self.clone()
        })
    }

    pub fn limited(self, figures: usize, props: usize) -> Option<Self> {
        let is_placed = match self.place {
            Place::World(point) => point.is_finite(),
            Place::Pinned { pin, offset } => {
                offset.is_finite()
                    && pin.point.is_finite()
                    && pin.point.length() <= 4.0 * FARTHEST
                    && pin.thing.exists(figures, props)
            }
        };
        let is_turned = self.rotation.is_finite() && self.rotation.length() > 0.5;
        let is_sound = self.letter.is_finite() && self.color.is_finite();
        (is_placed && is_turned && is_sound).then(|| {
            let mut note = Self {
                text: self.text.chars().take(MOST_LETTERS).collect(),
                place: self.place,
                rotation: self.rotation.normalize(),
                letter: self.letter.clamp(LEAST_LETTER, MOST_LETTER),
                color: self.color.clamp(Vec3::ZERO, Vec3::ONE),
                outline: self.outline,
            };
            note.move_by(Vec3::ZERO);
            note
        })
    }
}

pub fn letter_for(half_height: f32) -> f32 {
    (half_height * SHARE).clamp(LEAST_LETTER, MOST_LETTER)
}

pub fn facing(camera: &OrbitCamera) -> Quat {
    Quat::from_rotation_y(camera.yaw) * Quat::from_rotation_x(-camera.pitch)
}

pub fn standing(camera: &OrbitCamera) -> Quat {
    if camera.pitch.abs() > STEEP {
        facing(camera)
    } else {
        Quat::from_rotation_y(camera.yaw)
    }
}

pub fn straightened(rotation: Quat) -> Quat {
    let front = rotation * Vec3::Z;
    let flat = front.with_y(0.0);
    let yaw = if flat.length() > 1e-3 {
        flat.x.atan2(flat.z)
    } else {
        let right = rotation * Vec3::X;
        right.x.atan2(right.z) - FRAC_PI_2
    };
    Quat::from_rotation_y(yaw)
}

pub fn plate(center: Vec3, rotation: Quat) -> Affine3A {
    Affine3A::from_rotation_translation(rotation, center)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_note_goes_where_its_point_goes() {
        let pin = Pin {
            thing: Thing::Floor,
            point: Vec3::ZERO,
        };
        let offset = Vec3::new(0.2, 0.1, 0.05);
        let spot = Spot {
            point: Vec3::ONE,
            turn: Quat::from_rotation_z(FRAC_PI_2),
        };
        let mut note = Note::new(Place::Pinned { pin, offset });
        assert_eq!(note.plate(None), None);
        let (center, rotation) = note.plate(Some(spot)).unwrap();
        let turned = Vec3::new(-0.1, 0.2, 0.05);
        assert!(center.distance(Vec3::ONE + turned) < 1e-5);
        assert!((rotation * Vec3::X).distance(Vec3::Y) < 1e-5);

        let wanted = (Vec3::new(0.3, 1.2, 0.4), Quat::from_rotation_y(0.7));
        note.put(Some((pin, spot)), wanted.0, wanted.1);
        assert_eq!(note.pin(), Some(pin));
        let (center, rotation) = note.plate(Some(spot)).unwrap();
        assert!(center.distance(wanted.0) < 1e-5);
        assert!(rotation.angle_between(wanted.1) < 1e-2);

        note.put(None, offset, wanted.1);
        assert_eq!(note.plate(None), Some((offset, wanted.1)));
    }

    #[test]
    fn a_new_note_stands_upright_unless_seen_from_above() {
        let mut camera = OrbitCamera::default();
        (camera.yaw, camera.pitch) = (0.7, 0.3);
        let turn = standing(&camera);
        assert!((turn * Vec3::Y).distance(Vec3::Y) < 1e-5);
        assert!((turn * Vec3::X).distance(camera.sides().0) < 1e-4);
        camera.pitch = 1.4;
        for turn in [standing(&camera), facing(&camera)] {
            assert!((turn * Vec3::Z).distance(-camera.forward()) < 1e-4);
        }
        let straight = straightened(facing(&camera));
        assert!((straight * Vec3::X).distance(camera.sides().0) < 1e-3);
        let lying = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-FRAC_PI_2);
        let straight = straightened(lying);
        assert!((straight * Vec3::X).distance(lying * Vec3::X) < 1e-3);
        assert!((straight * Vec3::Y).distance(Vec3::Y) < 1e-5);
    }

    #[test]
    fn saved_notes_are_checked_before_use() {
        let on = |thing: Thing| {
            Note::new(Place::Pinned {
                pin: Pin {
                    thing,
                    point: Vec3::ONE,
                },
                offset: Vec3::ZERO,
            })
        };
        let body = |figure: usize| Thing::Body {
            figure,
            bone: Bone::Head,
        };
        assert!(on(body(1)).limited(2, 0).is_some());
        assert!(on(body(2)).limited(2, 0).is_none());
        assert!(on(Thing::Prop(0)).limited(2, 0).is_none());
        let broken = Note::new(Place::World(Vec3::NAN));
        assert!(broken.limited(1, 0).is_none());
        let mut unturned = Note::new(Place::World(Vec3::ZERO));
        unturned.rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
        assert!(unturned.limited(1, 0).is_none());
        let mut huge = Note::new(Place::World(Vec3::splat(900.0)));
        huge.letter = 50.0;
        huge.text = "a".repeat(MOST_LETTERS + 5);
        let huge = huge.limited(1, 0).unwrap();
        assert_eq!(huge.letter, MOST_LETTER);
        assert_eq!(huge.text.len(), MOST_LETTERS);
        assert!(huge.plate(None).unwrap().0.length() <= 2.0 * FARTHEST + 0.01);
    }
}
