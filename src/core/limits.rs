use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3};

use crate::core::skeleton::Bone;

type Range = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub enum Limit {
    Free,
    Hinge {
        flex: Range,
        twist: Range,
    },
    Ball {
        before: Quat,
        after: Quat,
        x: Range,
        twist: Range,
        z: Range,
    },
}

pub const THUMB_FRAME: f32 = -60.0 * PI / 180.0;

impl Limit {
    pub fn of(bone: Bone) -> Self {
        use Bone::*;
        let ball = |x, twist, z| Self::Ball {
            before: Quat::IDENTITY,
            after: Quat::IDENTITY,
            x: radians(x),
            twist: radians(twist),
            z: radians(z),
        };
        let bend = |turn: f32, z| Self::Ball {
            before: Quat::from_rotation_y(turn),
            after: Quat::from_rotation_y(turn),
            x: [0.0; 2],
            twist: [0.0; 2],
            z: radians(z),
        };
        let left = match bone.on_left() {
            Root | Pelvis => Self::Free,
            Waist => ball([-15.0, 35.0], [-25.0, 25.0], [-20.0, 20.0]),
            Chest => ball([-20.0, 35.0], [-30.0, 30.0], [-20.0, 20.0]),
            Neck => ball([-35.0, 35.0], [-40.0, 40.0], [-25.0, 25.0]),
            Head => ball([-30.0, 30.0], [-45.0, 45.0], [-20.0, 20.0]),
            ClavicleLeft => {
                let along_bone = Quat::from_rotation_arc(Vec3::NEG_Y, Vec3::X);
                Self::Ball {
                    before: along_bone,
                    after: along_bone,
                    x: radians([-25.0, 20.0]),
                    twist: [0.0; 2],
                    z: radians([-10.0, 35.0]),
                }
            }
            UpperArmLeft => Self::Ball {
                before: Quat::from_rotation_arc(
                    Vec3::NEG_Y,
                    Vec3::new(0.65, -0.1, 0.5).normalize(),
                ),
                after: Quat::IDENTITY,
                x: radians([-115.0, 115.0]),
                twist: radians([-95.0, 95.0]),
                z: radians([-115.0, 115.0]),
            },
            ForearmLeft => Self::Hinge {
                flex: radians([-150.0, 0.0]),
                twist: radians([-85.0, 85.0]),
            },
            HandLeft => ball([-25.0, 30.0], [0.0; 2], [-75.0, 70.0]),
            ThighLeft => ball([-130.0, 35.0], [-45.0, 75.0], [-30.0, 80.0]),
            ShinLeft => Self::Hinge {
                flex: radians([0.0, 150.0]),
                twist: [0.0; 2],
            },
            FootLeft => ball([-45.0, 55.0], [-30.0, 30.0], [-25.0, 25.0]),
            ToesLeft => Self::Hinge {
                flex: radians([-70.0, 40.0]),
                twist: [0.0; 2],
            },
            _ => match bone.digit() {
                Some((0, 0)) => ball([-75.0, 15.0], [-45.0, 45.0], [-65.0, 30.0]),
                Some((0, 1)) => bend(THUMB_FRAME, [-70.0, 10.0]),
                Some((0, _)) => bend(THUMB_FRAME, [-85.0, 15.0]),
                Some((_, 0)) => ball([-20.0, 20.0], [0.0; 2], [-95.0, 30.0]),
                Some((_, 1)) => bend(0.0, [-115.0, 5.0]),
                Some(_) => bend(0.0, [-80.0, 10.0]),
                None => Self::Free,
            },
        };
        if bone.is_right() {
            left.mirrored()
        } else {
            left
        }
    }

    fn mirrored(self) -> Self {
        let flip = |[min, max]: Range| [-max, -min];
        match self {
            Self::Free => Self::Free,
            Self::Hinge { flex, twist } => Self::Hinge {
                flex,
                twist: flip(twist),
            },
            Self::Ball {
                before,
                after,
                x,
                twist,
                z,
            } => Self::Ball {
                before: mirrored(before),
                after: mirrored(after),
                x,
                twist: flip(twist),
                z: flip(z),
            },
        }
    }

    pub fn constrain(&self, rotation: Quat) -> Quat {
        match *self {
            Self::Free => rotation.normalize(),
            Self::Hinge { flex, twist } => {
                let (flex_angle, twist_angle) = hinge_angles(rotation, flex);
                hinge_rotation(
                    clamp_angle(flex_angle, flex),
                    clamp_angle(twist_angle, twist),
                )
            }
            Self::Ball {
                before,
                after,
                x,
                twist,
                z,
            } => {
                let inner = before.inverse() * rotation * after;
                let (swing, twist_angle) = swing_twist(inner);
                let swing = clamp_swing(swing, x, z);
                let twist = Quat::from_rotation_y(clamp_angle(twist_angle, twist));
                (before * Quat::from_scaled_axis(swing) * twist * after.inverse()).normalize()
            }
        }
    }

    pub fn axes(&self, parent: Quat, bone: Quat) -> [Option<Vec3>; 3] {
        let allowed = |range: Range, axis: Vec3| (range[1] > range[0]).then_some(axis);
        match *self {
            Self::Free => [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| Some(bone * axis)),
            Self::Hinge { flex, twist } => [
                allowed(flex, parent * Vec3::X),
                allowed(twist, bone * Vec3::Y),
                None,
            ],
            Self::Ball {
                after, x, twist, z, ..
            } => {
                let bone = bone * after;
                [
                    allowed(x, bone * Vec3::X),
                    allowed(twist, bone * Vec3::Y),
                    allowed(z, bone * Vec3::Z),
                ]
            }
        }
    }
}

pub fn mirrored(rotation: Quat) -> Quat {
    Quat::from_xyzw(rotation.x, -rotation.y, -rotation.z, rotation.w)
}

pub fn hinge_rotation(flex: f32, twist: f32) -> Quat {
    Quat::from_rotation_x(flex) * Quat::from_rotation_y(twist)
}

pub fn hinge_angles(rotation: Quat, flex_range: Range) -> (f32, f32) {
    let along = rotation * Vec3::NEG_Y;
    let flex = wrap_around((-along.z).atan2(-along.y), middle(flex_range));
    let (_, twist) = swing_twist(Quat::from_rotation_x(-flex) * rotation);
    (flex, twist)
}

fn swing_twist(rotation: Quat) -> (Vec3, f32) {
    let length = rotation.y.hypot(rotation.w);
    if length < 1e-6 {
        return (rotation.to_scaled_axis(), 0.0);
    }
    let twist = Quat::from_xyzw(0.0, rotation.y / length, 0.0, rotation.w / length);
    let mut swing = rotation * twist.inverse();
    if swing.w < 0.0 {
        swing = -swing;
    }
    let angle = wrap_around(2.0 * rotation.y.atan2(rotation.w), 0.0);
    (swing.to_scaled_axis(), angle)
}

fn clamp_swing(swing: Vec3, x: Range, z: Range) -> Vec3 {
    let share = |value: f32, [min, max]: Range| {
        let bound = if value < 0.0 { -min } else { max };
        if bound > 0.0 { value / bound } else { 0.0 }
    };
    let (share_x, share_z) = (share(swing.x, x), share(swing.z, z));
    let allowed = |share: f32, value: f32| if share == 0.0 { 0.0 } else { value };
    let inside = Vec3::new(allowed(share_x, swing.x), 0.0, allowed(share_z, swing.z));
    inside / share_x.hypot(share_z).max(1.0)
}

fn clamp_angle(angle: f32, range: Range) -> f32 {
    wrap_around(angle, middle(range)).clamp(range[0], range[1])
}

fn wrap_around(angle: f32, center: f32) -> f32 {
    (angle - center + PI).rem_euclid(TAU) - PI + center
}

fn middle([min, max]: Range) -> f32 {
    (min + max) / 2.0
}

fn radians(degrees: Range) -> Range {
    degrees.map(f32::to_radians)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pose::Pose;
    use crate::core::skeleton::Skeleton;

    fn sample_rotations() -> impl Iterator<Item = Quat> {
        (0..600).map(|i| {
            let i = i as f32;
            Quat::from_axis_angle(
                Vec3::new((i * 1.7).sin(), (i * 2.3).cos(), (i * 0.9).sin() + 0.01).normalize(),
                i * 0.37,
            )
        })
    }

    #[test]
    fn neutral_pose_is_inside_the_limits() {
        let pose = Pose::neutral(&Skeleton::default());
        for bone in Bone::ALL {
            let rotation = pose.rotation(bone);
            let constrained = Limit::of(bone).constrain(rotation);
            assert!(rotation.angle_between(constrained) < 2e-3, "{bone:?}");
        }
    }

    #[test]
    fn constraining_twice_changes_nothing() {
        for bone in Bone::ALL {
            let limit = Limit::of(bone);
            for rotation in sample_rotations() {
                let once = limit.constrain(rotation);
                let twice = limit.constrain(once);
                assert!(once.is_finite() && once.is_normalized());
                assert!(once.angle_between(twice) < 5e-3, "{bone:?} {rotation}");
            }
        }
    }

    #[test]
    fn elbows_and_knees_never_bend_backwards() {
        use Bone::*;
        for (bone, forward) in [
            (ForearmLeft, 1.0),
            (ForearmRight, 1.0),
            (ShinLeft, -1.0),
            (ShinRight, -1.0),
        ] {
            for rotation in sample_rotations() {
                let tip = Limit::of(bone).constrain(rotation) * Vec3::NEG_Y;
                assert!(tip.z * forward > -1e-4, "{bone:?} {tip}");
                assert!(tip.x.abs() < 1e-4, "{bone:?} dobra de lado: {tip}");
            }
        }
    }

    #[test]
    fn both_sides_have_the_same_limits() {
        for left in Bone::ALL {
            let right = left.counterpart();
            for rotation in sample_rotations() {
                let one = mirrored(Limit::of(left).constrain(rotation));
                let other = Limit::of(right).constrain(mirrored(rotation));
                assert!(one.angle_between(other) < 5e-3, "{left:?}");
            }
        }
    }

    #[test]
    fn shoulder_reaches_everyday_directions_but_not_straight_back() {
        let limit = Limit::of(Bone::UpperArmLeft);
        let reach = |direction: Vec3| {
            let wanted = Quat::from_rotation_arc(Vec3::NEG_Y, direction.normalize());
            (limit.constrain(wanted) * Vec3::NEG_Y).angle_between(direction)
        };
        for direction in [
            Vec3::NEG_Y,
            Vec3::X,
            Vec3::Z,
            Vec3::new(0.1, 1.0, 0.05),
            Vec3::new(-0.6, 0.0, 0.8),
            Vec3::new(0.0, -1.0, -0.7),
        ] {
            assert!(reach(direction) < 0.02, "{direction}");
        }
        assert!(reach(Vec3::NEG_Z) > 0.15);
    }
}
