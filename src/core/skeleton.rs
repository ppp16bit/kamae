use glam::{Affine3A, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::pose::Pose;
use crate::core::proportions::Proportions;

pub const ANKLE_HEIGHT: f32 = 0.085;
pub const TOES: Vec3 = Vec3::new(0.003, 0.018 - ANKLE_HEIGHT, 0.118);
pub const HEAD_ABOVE_JOINT: f32 = 0.195;
pub const HEAD_BELOW_JOINT: f32 = 0.035;
const NOSE: Vec3 = Vec3::new(0.0, 0.045, 0.098);
const EYE: Vec3 = Vec3::new(0.032, 0.080, 0.090);
const EAR: Vec3 = Vec3::new(0.0755, 0.065, 0.0);

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bone {
    Root,
    Pelvis,
    Waist,
    Chest,
    Neck,
    Head,
    ClavicleLeft,
    UpperArmLeft,
    ForearmLeft,
    HandLeft,
    ThumbBaseLeft,
    ThumbMidLeft,
    ThumbTipLeft,
    IndexBaseLeft,
    IndexMidLeft,
    IndexTipLeft,
    MiddleBaseLeft,
    MiddleMidLeft,
    MiddleTipLeft,
    RingBaseLeft,
    RingMidLeft,
    RingTipLeft,
    LittleBaseLeft,
    LittleMidLeft,
    LittleTipLeft,
    ThighLeft,
    ShinLeft,
    FootLeft,
    ToesLeft,
    ClavicleRight,
    UpperArmRight,
    ForearmRight,
    HandRight,
    ThumbBaseRight,
    ThumbMidRight,
    ThumbTipRight,
    IndexBaseRight,
    IndexMidRight,
    IndexTipRight,
    MiddleBaseRight,
    MiddleMidRight,
    MiddleTipRight,
    RingBaseRight,
    RingMidRight,
    RingTipRight,
    LittleBaseRight,
    LittleMidRight,
    LittleTipRight,
    ThighRight,
    ShinRight,
    FootRight,
    ToesRight,
}

impl Bone {
    pub const COUNT: usize = 52;
    const PER_SIDE: usize = 23;

    pub const ALL: [Self; Self::COUNT] = {
        use Bone::*;
        [
            Root,
            Pelvis,
            Waist,
            Chest,
            Neck,
            Head,
            ClavicleLeft,
            UpperArmLeft,
            ForearmLeft,
            HandLeft,
            ThumbBaseLeft,
            ThumbMidLeft,
            ThumbTipLeft,
            IndexBaseLeft,
            IndexMidLeft,
            IndexTipLeft,
            MiddleBaseLeft,
            MiddleMidLeft,
            MiddleTipLeft,
            RingBaseLeft,
            RingMidLeft,
            RingTipLeft,
            LittleBaseLeft,
            LittleMidLeft,
            LittleTipLeft,
            ThighLeft,
            ShinLeft,
            FootLeft,
            ToesLeft,
            ClavicleRight,
            UpperArmRight,
            ForearmRight,
            HandRight,
            ThumbBaseRight,
            ThumbMidRight,
            ThumbTipRight,
            IndexBaseRight,
            IndexMidRight,
            IndexTipRight,
            MiddleBaseRight,
            MiddleMidRight,
            MiddleTipRight,
            RingBaseRight,
            RingMidRight,
            RingTipRight,
            LittleBaseRight,
            LittleMidRight,
            LittleTipRight,
            ThighRight,
            ShinRight,
            FootRight,
            ToesRight,
        ]
    };

    pub const DIGITS: [[Self; 3]; 5] = {
        use Bone::*;
        [
            [ThumbBaseLeft, ThumbMidLeft, ThumbTipLeft],
            [IndexBaseLeft, IndexMidLeft, IndexTipLeft],
            [MiddleBaseLeft, MiddleMidLeft, MiddleTipLeft],
            [RingBaseLeft, RingMidLeft, RingTipLeft],
            [LittleBaseLeft, LittleMidLeft, LittleTipLeft],
        ]
    };

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn is_right(self) -> bool {
        self >= Self::ClavicleRight
    }

    pub fn counterpart(self) -> Self {
        if self.is_right() {
            Self::ALL[self.index() - Self::PER_SIDE]
        } else if self >= Self::ClavicleLeft {
            Self::ALL[self.index() + Self::PER_SIDE]
        } else {
            self
        }
    }

    pub fn on_left(self) -> Self {
        if self.is_right() {
            self.counterpart()
        } else {
            self
        }
    }

    pub fn digit(self) -> Option<(usize, usize)> {
        let place = self
            .on_left()
            .index()
            .checked_sub(Self::ThumbBaseLeft.index())?;
        (place < 15).then_some((place / 3, place % 3))
    }

    pub fn holder(self) -> Self {
        let holder = match self.on_left() {
            Self::ToesLeft => Self::FootLeft,
            _ if self.digit().is_some() => Self::HandLeft,
            _ => return self,
        };
        if self.is_right() {
            holder.counterpart()
        } else {
            holder
        }
    }

    pub fn branch(self) -> Vec<Self> {
        let within = |bone: &Self| {
            std::iter::successors(Some(*bone), |bone| bone.parent()).any(|bone| bone == self)
        };
        Self::ALL.into_iter().filter(within).collect()
    }

    pub fn parent(self) -> Option<Self> {
        use Bone::*;
        if self.is_right() {
            return self.counterpart().parent().map(Self::counterpart);
        }
        if let Some((_, joint)) = self.digit() {
            return Some(match joint {
                0 => HandLeft,
                _ => Self::ALL[self.index() - 1],
            });
        }
        Some(match self {
            Pelvis => Root,
            Waist | ThighLeft => Pelvis,
            Chest => Waist,
            Neck | ClavicleLeft => Chest,
            Head => Neck,
            UpperArmLeft => ClavicleLeft,
            ForearmLeft => UpperArmLeft,
            HandLeft => ForearmLeft,
            ShinLeft => ThighLeft,
            FootLeft => ShinLeft,
            ToesLeft => FootLeft,
            _ => return None,
        })
    }
}

struct Digit {
    base: Vec3,
    lengths: [f32; 3],
    radius: f32,
}

const DIGITS: [Digit; 5] = [
    Digit {
        base: Vec3::new(-0.006, -0.024, 0.018),
        lengths: [0.042, 0.030, 0.026],
        radius: 0.0112,
    },
    Digit {
        base: Vec3::new(0.0, -0.093, 0.0295),
        lengths: [0.038, 0.022, 0.020],
        radius: 0.0088,
    },
    Digit {
        base: Vec3::new(0.0, -0.096, 0.0100),
        lengths: [0.041, 0.025, 0.021],
        radius: 0.0090,
    },
    Digit {
        base: Vec3::new(0.0, -0.092, -0.0095),
        lengths: [0.038, 0.023, 0.020],
        radius: 0.0086,
    },
    Digit {
        base: Vec3::new(0.0, -0.084, -0.0280),
        lengths: [0.030, 0.018, 0.018],
        radius: 0.0077,
    },
];

pub fn rotation_of(transform: &Affine3A) -> Quat {
    Quat::from_mat3a(&transform.matrix3)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trunk {
    pub bone: Bone,
    pub center: Vec3,
    pub radii: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guides {
    pub joint_radii: [f32; Bone::COUNT],
    pub tip_lengths: [f32; 5],
    pub ribs: Vec2,
    pub hips: Vec2,
    pub crotch: f32,
    pub trunk: [Trunk; 4],
    pub face: [Vec3; 3],
}

#[derive(Clone, Debug)]
pub struct Skeleton {
    offsets: [Vec3; Bone::COUNT],
    head_length: f32,
    guides: Guides,
}

impl Default for Skeleton {
    fn default() -> Self {
        Self::new(&Proportions::default())
    }
}

impl Skeleton {
    pub fn new(proportions: &Proportions) -> Self {
        use Bone::*;
        let Proportions {
            head,
            torso,
            shoulders,
            hips,
            arms,
            hands,
            legs,
            feet,
        } = proportions;
        let depth = torso.width.sqrt();
        let hand_depth = hands.width.sqrt();
        let place = |bone: Bone| match bone {
            Waist => Vec3::new(0.0, 0.11 * hips.length, 0.0),
            Chest => Vec3::new(0.0, 0.11 * torso.length, 0.0),
            Neck => Vec3::new(0.0, 0.29 * torso.length, -0.030 * depth),
            Head => Vec3::new(0.0, 0.095 * torso.length, 0.034),
            ClavicleLeft => Vec3::new(0.022, 0.25 * torso.length, 0.036 * depth),
            UpperArmLeft => Vec3::new(
                0.18 * torso.width * shoulders.width - 0.022,
                0.0,
                -0.050 * depth,
            ),
            ForearmLeft => Vec3::new(0.0, -0.29 * arms.length, 0.0),
            HandLeft => Vec3::new(0.0, -0.25 * arms.length, 0.0),
            ThighLeft => Vec3::new(0.092 * hips.width, -0.03 * hips.length, 0.0),
            ShinLeft => Vec3::new(0.0, -0.43 * legs.length, 0.0),
            FootLeft => Vec3::new(0.0, -0.405 * legs.length, 0.0),
            ToesLeft => TOES * Vec3::new(feet.width, 1.0, feet.length),
            _ => match bone.digit() {
                Some((digit, 0)) => {
                    DIGITS[digit].base * Vec3::new(hand_depth, hands.length, hands.width)
                }
                Some((digit, joint)) => {
                    Vec3::NEG_Y * DIGITS[digit].lengths[joint - 1] * hands.length
                }
                None => Vec3::ZERO,
            },
        };
        let radius = |bone: Bone| match bone {
            Neck | Head => 0.050 * depth,
            ClavicleLeft => 0.018 * shoulders.length,
            UpperArmLeft => 0.050 * arms.width * shoulders.length,
            ForearmLeft => 0.038 * arms.width,
            HandLeft => 0.022 * arms.width,
            ThighLeft => 0.074 * legs.width,
            ShinLeft => 0.049 * legs.width,
            FootLeft => 0.035 * legs.width,
            ToesLeft => 0.016,
            _ => match bone.digit() {
                Some((digit, joint)) => {
                    DIGITS[digit].radius * [1.0, 0.94, 0.86][joint] * hand_depth
                }
                None => 0.050,
            },
        };
        Self {
            offsets: Bone::ALL.map(|bone| {
                let offset = place(bone.on_left());
                if bone.is_right() {
                    offset * Vec3::new(-1.0, 1.0, 1.0)
                } else {
                    offset
                }
            }),
            head_length: proportions.head.length,
            guides: Guides {
                joint_radii: Bone::ALL.map(|bone| radius(bone.on_left())),
                tip_lengths: DIGITS.map(|digit| digit.lengths[2] * hands.length),
                ribs: Vec2::new(0.118 * torso.width, 0.030 * torso.length),
                hips: Vec2::new(0.122 * hips.width, 0.055 * hips.length),
                crotch: -0.100 * hips.length,
                trunk: [
                    (Pelvis, hips, [0.0, -0.010, -0.010], [0.142, 0.092, 0.090]),
                    (Waist, torso, [0.0, 0.050, 0.0], [0.114, 0.118, 0.086]),
                    (Chest, torso, [0.0, 0.122, 0.0], [0.143, 0.178, 0.106]),
                    (Neck, torso, [0.0, 0.050, 0.004], [0.054, 0.080, 0.054]),
                ]
                .map(|(bone, size, center, radii)| {
                    let scale = Vec3::new(size.width, size.length, size.width.sqrt());
                    Trunk {
                        bone,
                        center: Vec3::from(center) * scale,
                        radii: Vec3::from(radii) * scale,
                    }
                }),
                face: [NOSE, EYE, EAR]
                    .map(|point| point * Vec3::new(head.width, head.length, head.width.sqrt())),
            },
        }
    }

    pub fn guides(&self) -> Guides {
        self.guides
    }

    pub fn standing_height(&self) -> f32 {
        let world = self.world_transforms(&Pose::neutral(self));
        world[Bone::Head.index()].translation.y + HEAD_ABOVE_JOINT * self.head_length
    }

    pub fn height_in_heads(&self) -> f32 {
        let head = (HEAD_ABOVE_JOINT + HEAD_BELOW_JOINT) * self.head_length;
        self.standing_height() / head
    }

    pub fn offset(&self, bone: Bone) -> Vec3 {
        self.offsets[bone.index()]
    }

    pub fn world_transforms(&self, pose: &Pose) -> [Affine3A; Bone::COUNT] {
        let mut world = [Affine3A::IDENTITY; Bone::COUNT];
        for bone in Bone::ALL {
            let local = Affine3A::from_rotation_translation(pose.rotation(bone), self.offset(bone));
            world[bone.index()] = match bone.parent() {
                Some(parent) => world[parent.index()] * local,
                None => Affine3A::from_translation(pose.root_position) * local,
            };
        }
        world
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents_come_before_children() {
        for (index, bone) in Bone::ALL.into_iter().enumerate() {
            assert_eq!(bone.index(), index);
            match bone.parent() {
                Some(parent) => assert!(parent.index() < index, "{bone:?}"),
                None => assert_eq!(bone, Bone::Root),
            }
        }
    }

    #[test]
    fn both_sides_have_the_same_bones() {
        for bone in Bone::ALL {
            assert_eq!(bone.counterpart().counterpart(), bone);
            assert_eq!(
                bone.counterpart().parent(),
                bone.parent().map(Bone::counterpart)
            );
            let name = format!("{bone:?}");
            let other = match name.strip_suffix("Left") {
                Some(stem) => format!("{stem}Right"),
                None => name.replace("Right", "Left"),
            };
            assert_eq!(format!("{:?}", bone.counterpart()), other);
        }
        assert_eq!(Bone::HandRight.branch().len(), 16);
        assert_eq!(Bone::LittleTipRight.holder(), Bone::HandRight);
        assert_eq!(Bone::ToesLeft.holder(), Bone::FootLeft);
        assert_eq!(Bone::ThighLeft.holder(), Bone::ThighLeft);
        assert_eq!(Bone::RingMidRight.digit(), Some((3, 1)));
    }

    #[test]
    fn rotating_a_bone_moves_only_its_descendants() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        let before = skeleton.world_transforms(&pose);
        pose.set_rotation(Bone::UpperArmLeft, Quat::from_rotation_x(-1.0));
        let after = skeleton.world_transforms(&pose);

        for bone in Bone::ALL {
            let moved = before[bone.index()].translation != after[bone.index()].translation;
            let below_shoulder = Bone::ForearmLeft.branch().contains(&bone);
            assert_eq!(moved, below_shoulder, "{bone:?}");
        }
        let hand = Bone::HandLeft.index();
        assert!(after[hand].translation.z > before[hand].translation.z + 0.2);
    }

    #[test]
    fn bone_lengths_do_not_depend_on_the_pose() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        for (index, bone) in Bone::ALL.into_iter().enumerate() {
            pose.set_rotation(bone, Quat::from_rotation_z(index as f32));
        }
        let world = skeleton.world_transforms(&pose);
        for bone in Bone::ALL {
            let Some(parent) = bone.parent() else {
                continue;
            };
            let distance = world[bone.index()]
                .translation
                .distance(world[parent.index()].translation);
            assert!((distance - skeleton.offset(bone).length()).abs() < 1e-5);
        }
    }

    #[test]
    fn height_in_heads_follows_the_proportions() {
        let heads = |change: fn(&mut Proportions)| {
            let mut proportions = Proportions::default();
            change(&mut proportions);
            Skeleton::new(&proportions).height_in_heads()
        };
        let standard = heads(|_| {});
        assert!((7.0..8.0).contains(&standard), "{standard}");
        assert!(heads(|p| p.head.length = 2.0) < 4.5);
        assert!(heads(|p| p.legs.length = 1.2) > standard + 0.6);
        assert!((heads(|p| p.arms.length = 1.5) - standard).abs() < 1e-4);
    }
}
