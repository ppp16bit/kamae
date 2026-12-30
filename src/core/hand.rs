use glam::{Quat, Vec2, Vec3};

use crate::core::limits::{THUMB_FRAME, mirrored};
use crate::core::pose::Pose;
use crate::core::skeleton::{Bone, Skeleton};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Open,
    Relaxed,
    Fist,
    Pointing,
    Holding,
}

const CLOSED: [f32; 3] = [90.0, 100.0, 62.0];
const WIDEST_GRIP: f32 = 0.045;

struct Angles {
    thumb_swing: [f32; 2],
    thumb_twist: f32,
    thumb_curls: [f32; 2],
    spreads: [f32; 4],
    curls: [[f32; 3]; 4],
}

impl Grip {
    pub const ALL: [Self; 5] = [
        Self::Open,
        Self::Relaxed,
        Self::Fist,
        Self::Pointing,
        Self::Holding,
    ];

    fn angles(self) -> Angles {
        match self {
            Self::Open => Angles {
                thumb_swing: [-48.0, 0.0],
                thumb_twist: 0.0,
                thumb_curls: [0.0, -4.0],
                spreads: [10.0, 2.0, -6.0, -15.0],
                curls: [[0.0, 2.0, 2.0]; 4],
            },
            Self::Relaxed => Angles {
                thumb_swing: [-30.0, -14.0],
                thumb_twist: 0.0,
                thumb_curls: [12.0, 14.0],
                spreads: [3.0, 0.0, -2.0, -5.0],
                curls: [
                    [12.0, 20.0, 9.0],
                    [16.0, 24.0, 11.0],
                    [19.0, 27.0, 13.0],
                    [21.0, 28.0, 14.0],
                ],
            },
            Self::Fist => Angles {
                thumb_swing: [-38.0, -48.0],
                thumb_twist: -26.0,
                thumb_curls: [65.0, 48.0],
                spreads: [0.0; 4],
                curls: [CLOSED; 4],
            },
            Self::Pointing => Angles {
                thumb_swing: [-38.0, -48.0],
                thumb_twist: -26.0,
                thumb_curls: [65.0, 48.0],
                spreads: [0.0; 4],
                curls: [[2.0, 4.0, 2.0], CLOSED, CLOSED, CLOSED],
            },
            Self::Holding => Angles {
                thumb_swing: [-51.0, -45.0],
                thumb_twist: -19.0,
                thumb_curls: [60.0, 8.0],
                spreads: [2.0, 0.0, 0.0, -2.0],
                curls: [
                    [50.0, 62.0, 34.0],
                    [54.0, 64.0, 36.0],
                    [58.0, 66.0, 38.0],
                    [62.0, 66.0, 38.0],
                ],
            },
        }
    }

    pub fn apply(self, pose: &mut Pose, hand: Bone) {
        let angles = self.angles();
        let mut set = |bone: Bone, rotation: Quat| {
            if hand.is_right() {
                pose.set_limited(bone.counterpart(), mirrored(rotation));
            } else {
                pose.set_limited(bone, rotation);
            }
        };
        let [thumb, fingers @ ..] = Bone::DIGITS;
        let [x, z] = angles.thumb_swing.map(f32::to_radians);
        let twist = Quat::from_rotation_y(angles.thumb_twist.to_radians());
        set(
            thumb[0],
            Quat::from_scaled_axis(Vec3::new(x, 0.0, z)) * twist,
        );
        for (bone, degrees) in thumb[1..].iter().zip(angles.thumb_curls) {
            set(*bone, curl(*bone, degrees.to_radians()));
        }
        for ((finger, spread), curls) in fingers.into_iter().zip(angles.spreads).zip(angles.curls) {
            let [base, middle, tip] = curls.map(f32::to_radians);
            let swing = Vec3::new(-spread.to_radians(), 0.0, -base);
            set(finger[0], Quat::from_scaled_axis(swing));
            set(finger[1], curl(finger[1], middle));
            set(finger[2], curl(finger[2], tip));
        }
    }
}

pub fn wrap(skeleton: &Skeleton, pose: &mut Pose, hand: Bone, center: Vec3, radius: f32) {
    Grip::Holding.apply(pose, hand);
    let mut relaxed = pose.clone();
    Grip::Relaxed.apply(&mut relaxed, hand);
    let side = if hand.is_right() { -1.0 } else { 1.0 };
    let guides = skeleton.guides();
    let center = Vec2::new(center.x * side, center.y);
    for (digit, bones) in Bone::DIGITS.into_iter().enumerate() {
        let bones = bones.map(|bone| if side < 0.0 { bone.counterpart() } else { bone });
        if digit == 0 {
            for bone in bones {
                let share = (radius / WIDEST_GRIP).powi(2).min(1.0);
                let rotation = pose.rotation(bone).slerp(relaxed.rotation(bone), share);
                pose.set_limited(bone, rotation);
            }
            continue;
        }
        let lengths = [
            skeleton.offset(bones[1]).length(),
            skeleton.offset(bones[2]).length(),
            guides.tip_lengths[digit],
        ];
        let mut joint = Vec2::new(0.0, skeleton.offset(bones[0]).y);
        let mut turned = 0.0;
        for ((bone, length), most) in bones.into_iter().zip(lengths).zip(CLOSED) {
            let clear = radius + guides.joint_radii[bone.index()];
            let end = |degrees: f32| {
                let angle = (turned + degrees).to_radians();
                joint - Vec2::new(angle.sin(), angle.cos()) * length
            };
            let steps = (0..=most as usize).map(|step| step as f32);
            let bend = steps
                .take_while(|bend| distance_to_segment(center, joint, end(*bend)) >= clear)
                .last()
                .unwrap_or(0.0);
            joint = end(bend);
            turned += bend;
            let bend = bend.to_radians();
            if bone == bones[0] {
                let swing = pose.rotation(bone).to_scaled_axis();
                let swing = Vec3::new(swing.x, 0.0, -bend * side);
                pose.set_limited(bone, Quat::from_scaled_axis(swing));
            } else {
                pose.set_limited(bone, curl(bone, bend));
            }
        }
    }
}

fn distance_to_segment(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let along = to - from;
    let share = (point - from).dot(along) / along.length_squared();
    point.distance(from + along * share.clamp(0.0, 1.0))
}

pub fn curl(bone: Bone, angle: f32) -> Quat {
    let axis = match bone.digit() {
        Some((0, _)) => Quat::from_rotation_y(THUMB_FRAME) * Vec3::Z,
        _ => Vec3::Z,
    };
    let rotation = Quat::from_axis_angle(axis, -angle);
    if bone.is_right() {
        mirrored(rotation)
    } else {
        rotation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn posed(grip: Grip, hand: Bone) -> (Skeleton, Pose) {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        grip.apply(&mut pose, hand);
        (skeleton, pose)
    }

    fn fingertip_distances(grip: Grip) -> [f32; 5] {
        let (skeleton, pose) = posed(grip, Bone::HandLeft);
        let world = skeleton.world_transforms(&pose);
        let hand = world[Bone::HandLeft.index()].translation;
        Bone::DIGITS.map(|digit| world[digit[2].index()].translation.distance(hand))
    }

    #[test]
    fn grips_change_only_the_chosen_hand_and_mirror_each_other() {
        for grip in Grip::ALL {
            let (skeleton, left) = posed(grip, Bone::HandLeft);
            let (_, right) = posed(grip, Bone::HandRight);
            let neutral = Pose::neutral(&skeleton);
            for bone in Bone::ALL {
                let digit = bone.digit().is_some();
                if !digit || bone.is_right() {
                    assert_eq!(left.rotation(bone), neutral.rotation(bone), "{bone:?}");
                }
                if digit && !bone.is_right() {
                    let other = mirrored(right.rotation(bone.counterpart()));
                    assert!(left.rotation(bone).angle_between(other) < 2e-3, "{bone:?}");
                }
            }
        }
    }

    #[test]
    fn wrapping_closes_the_fingers_around_the_object_without_entering_it() {
        let skeleton = Skeleton::default();
        for hand in [Bone::HandLeft, Bone::HandRight] {
            let palm = if hand.is_right() { 1.0 } else { -1.0 };
            let mut openings = Vec::new();
            for radius in [0.012, 0.020, 0.030, 0.045] {
                let center = Vec3::new(palm * (0.015 + radius), -0.085, 0.0);
                let mut pose = Pose::neutral(&skeleton);
                wrap(&skeleton, &mut pose, hand, center, radius);
                let world = skeleton.world_transforms(&pose);
                let inverse = world[hand.index()].inverse();
                let mut turned = 0.0;
                for digit in 1..5 {
                    for bone in Bone::DIGITS[digit] {
                        let bone = if hand.is_right() {
                            bone.counterpart()
                        } else {
                            bone
                        };
                        let point = (inverse * world[bone.index()]).translation;
                        let gap = (Vec3::from(point) - center).truncate().length();
                        assert!(gap > radius + 0.003, "{bone:?} {radius}: {gap}");
                        turned += pose.rotation(bone).to_axis_angle().1;
                    }
                }
                openings.push(turned);
            }
            assert!(openings.is_sorted_by(|a, b| a > b), "{openings:?}");
        }
    }

    #[test]
    fn grips_fold_the_fingers_they_promise() {
        let open = fingertip_distances(Grip::Open);
        let fist = fingertip_distances(Grip::Fist);
        let pointing = fingertip_distances(Grip::Pointing);
        let holding = fingertip_distances(Grip::Holding);
        for finger in 1..5 {
            assert!(fist[finger] < holding[finger] && holding[finger] < open[finger]);
        }
        assert!((pointing[1] - open[1]).abs() < 0.005);
        assert!((pointing[2] - fist[2]).abs() < 1e-4);
    }

    #[test]
    fn curling_brings_every_fingertip_toward_the_palm() {
        for hand in [Bone::HandLeft, Bone::HandRight] {
            let (skeleton, pose) = posed(Grip::Open, hand);
            let mut bent = pose.clone();
            for bone in hand.branch() {
                if matches!(bone.digit(), Some((_, 1 | 2))) {
                    bent.set_limited(bone, pose.rotation(bone) * curl(bone, 0.6));
                }
            }
            let inverse = skeleton.world_transforms(&pose)[hand.index()].inverse();
            let (before, after) = (
                skeleton.world_transforms(&pose),
                skeleton.world_transforms(&bent),
            );
            let inward = if hand.is_right() { 1.0 } else { -1.0 };
            for bone in hand.branch() {
                if matches!(bone.digit(), Some((_, 2))) {
                    let tip = |world: &[glam::Affine3A; Bone::COUNT]| {
                        (inverse * world[bone.index()]).transform_point3(Vec3::NEG_Y * 0.02)
                    };
                    assert!((tip(&after) - tip(&before)).x * inward > 0.004, "{bone:?}");
                }
            }
        }
    }
}
