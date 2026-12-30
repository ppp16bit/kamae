mod catalog;

use glam::{Mat3, Quat, Vec3};

use crate::core::ground::Ground;
use crate::core::hand::Grip;
use crate::core::ik::{Limb, Reach, minimize};
use crate::core::limits::{Limit, hinge_rotation};
use crate::core::pose::Pose;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

pub use catalog::GROUPS;

type Direction = [f32; 3];
type Turn = [f32; 3];

const STRAIGHT: f32 = 0.15;
const SHRUG: f32 = 22.0;
const PLANT_ROUNDS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Leg {
    thigh: Direction,
    shin: Direction,
    toe: Direction,
    is_down: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Arm {
    Along(Direction, Direction),
    At(Bone, Direction, Direction),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hand {
    grip: Grip,
    aim: Option<[Direction; 2]>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Posture {
    pub name: &'static str,
    tilt: [f32; 2],
    waist: Turn,
    chest: Turn,
    neck: Turn,
    head: Turn,
    legs: [Leg; 2],
    arms: [Arm; 2],
    hands: [Hand; 2],
    lift: f32,
    is_seated: bool,
}

const fn down(thigh: Direction, shin: Direction, toe: Direction) -> Leg {
    Leg {
        thigh,
        shin,
        toe,
        is_down: true,
    }
}

const fn free(thigh: Direction, shin: Direction, toe: Direction) -> Leg {
    Leg {
        is_down: false,
        ..down(thigh, shin, toe)
    }
}

const fn loose(grip: Grip) -> Hand {
    Hand { grip, aim: None }
}

const fn aimed(grip: Grip, fingers: Direction, palm: Direction) -> Hand {
    Hand {
        grip,
        aim: Some([fingers, palm]),
    }
}

const UPRIGHT: Posture = Posture {
    name: "",
    tilt: [0.0; 2],
    waist: [0.0; 3],
    chest: [0.0; 3],
    neck: [0.0; 3],
    head: [0.0; 3],
    legs: [
        down([0.12, -1.0, 0.0], [0.05, -1.0, -0.03], [0.2, 0.0, 1.0]),
        down([-0.12, -1.0, 0.0], [-0.05, -1.0, -0.03], [-0.2, 0.0, 1.0]),
    ],
    arms: [
        Arm::Along([0.2, -1.0, 0.0], [0.08, -1.0, 0.25]),
        Arm::Along([-0.2, -1.0, 0.0], [-0.08, -1.0, 0.25]),
    ],
    hands: [loose(Grip::Relaxed); 2],
    lift: 0.0,
    is_seated: false,
};

impl Posture {
    pub fn pose(&self, skeleton: &Skeleton, ground: &Ground) -> Pose {
        let mut pose = Pose::neutral(skeleton);
        for bone in Bone::ALL {
            pose.set_rotation(bone, Quat::IDENTITY);
        }
        let [x, z] = self.tilt;
        pose.set_rotation(Bone::Pelvis, turned([x, 0.0, z]));
        for (bone, turn) in [
            (Bone::Waist, self.waist),
            (Bone::Chest, self.chest),
            (Bone::Neck, self.neck),
            (Bone::Head, self.head),
        ] {
            pose.set_limited(bone, turned(turn));
        }
        for (limb, leg) in Limb::LEGS.into_iter().zip(&self.legs) {
            leg.apply(skeleton, &mut pose, limb);
        }
        ground.rest(skeleton, &mut pose);
        for _ in 0..PLANT_ROUNDS {
            let gap = if self.is_seated {
                -ground.depth(skeleton, &pose, &[Bone::Pelvis])
            } else {
                self.farthest_gap(skeleton, ground, &pose)
            };
            pose.root_position.y -= gap;
            for (limb, leg) in Limb::LEGS.into_iter().zip(&self.legs) {
                if leg.is_down {
                    put_down(skeleton, ground, &mut pose, limb);
                }
            }
        }
        for ((limb, arm), hand) in Limb::ARMS.into_iter().zip(&self.arms).zip(&self.hands) {
            arm.apply(skeleton, &mut pose, limb);
            hand.apply(skeleton, &mut pose, limb);
        }
        ground.rest(skeleton, &mut pose);
        pose.root_position.y += self.lift;
        pose
    }

    fn farthest_gap(&self, skeleton: &Skeleton, ground: &Ground, pose: &Pose) -> f32 {
        let feet = Limb::LEGS.into_iter().zip(&self.legs);
        feet.filter(|(_, leg)| leg.is_down)
            .map(|(limb, _)| -ground.depth(skeleton, pose, &limb.end.branch()))
            .fold(0.0, f32::max)
    }

    pub fn apply(&self, skeleton: &Skeleton, ground: &Ground, pose: &mut Pose) {
        let place = pose.root_position;
        let facing = pose.rotation(Bone::Pelvis);
        let facing = Quat::from_rotation_y(2.0 * facing.y.atan2(facing.w));
        *pose = self.pose(skeleton, ground);
        pose.root_position.x = place.x;
        pose.root_position.z = place.z;
        pose.set_rotation(Bone::Pelvis, facing * pose.rotation(Bone::Pelvis));
    }
}

impl Leg {
    fn apply(&self, skeleton: &Skeleton, pose: &mut Pose, limb: Limb) {
        let [thigh, shin, toe] = [self.thigh, self.shin, self.toe].map(unit);
        bend(skeleton, pose, limb, thigh, shin);
        let up = if self.is_down { Vec3::Y } else { -shin };
        let up = up.reject_from_normalized(toe);
        let foot = frame(up.normalize_or(toe.any_orthonormal_vector()), toe);
        turn_toward(skeleton, pose, limb.end, foot);
    }
}

impl Arm {
    fn apply(&self, skeleton: &Skeleton, pose: &mut Pose, limb: Limb) {
        let directions = |pose: &Pose| match *self {
            Self::Along(upper, fore) => [unit(upper), unit(fore)],
            Self::At(bone, offset, elbow) => {
                let world = skeleton.world_transforms(pose);
                let shoulder = Vec3::from(world[limb.upper.index()].translation);
                let target = world[bone.index()].transform_point3(Vec3::from_array(offset));
                let lengths = [limb.lower, limb.end].map(|bone| skeleton.offset(bone).length());
                two_bones(target - shoulder, lengths, unit(elbow))
            }
        };
        let clavicle = limb.upper.parent().unwrap_or(limb.upper);
        let side = if limb.upper.is_right() { -1.0 } else { 1.0 };
        let chest = rotation_of(&skeleton.world_transforms(pose)[Bone::Chest.index()]);
        let raised = (chest.inverse() * directions(pose)[0]).y.max(0.0);
        pose.set_limited(clavicle, turned([0.0, 0.0, side * SHRUG * raised]));
        let [upper, fore] = directions(pose);
        bend(skeleton, pose, limb, upper, fore);
    }
}

impl Hand {
    fn apply(&self, skeleton: &Skeleton, pose: &mut Pose, limb: Limb) {
        self.grip.apply(pose, limb.end);
        let Some([fingers, palm]) = self.aim else {
            return;
        };
        let (fingers, palm) = (unit(fingers), unit(palm));
        let side = if limb.end.is_right() { 1.0 } else { -1.0 };
        let across = palm.reject_from_normalized(fingers).normalize() * side;
        let wanted = frame(-fingers, across.cross(-fingers));
        let upper = rotation_of(&skeleton.world_transforms(pose)[limb.upper.index()]);
        let along = pose.rotation(limb.lower) * Vec3::NEG_Y;
        let flex = (-along.z).atan2(-along.y);
        let local = |twist: f32| {
            let fore = Limit::of(limb.lower).constrain(hinge_rotation(flex, twist));
            (upper * fore).inverse() * wanted
        };
        let limit = Limit::of(limb.end);
        let twist = minimize([-1.48, 1.48], 0.0, |twist| {
            let local = local(twist);
            limit.constrain(local).angle_between(local) + 0.02 * twist.abs()
        });
        pose.set_limited(limb.lower, hinge_rotation(flex, twist));
        pose.set_limited(limb.end, local(twist));
    }
}

fn bend(skeleton: &Skeleton, pose: &mut Pose, limb: Limb, upper: Vec3, lower: Vec3) {
    let parent = limb.upper.parent().unwrap_or(Bone::Root);
    let parent = rotation_of(&skeleton.world_transforms(pose)[parent.index()]);
    let side = lower.reject_from_normalized(upper);
    let front = if side.length() > STRAIGHT {
        side * if limb.is_leg() { -1.0 } else { 1.0 }
    } else {
        let ahead = (parent * Vec3::Z).reject_from_normalized(upper);
        if ahead.length() > 0.3 {
            ahead
        } else {
            (parent * Vec3::Y * upper.dot(parent * Vec3::Z).signum()).reject_from_normalized(upper)
        }
    };
    let whole = frame(-upper, front.normalize());
    pose.set_limited(limb.upper, parent.inverse() * whole);
    let whole = rotation_of(&skeleton.world_transforms(pose)[limb.upper.index()]);
    let along = whole.inverse() * lower;
    let flex = (-along.z).atan2(-along.y);
    pose.set_limited(limb.lower, hinge_rotation(flex, 0.0));
}

fn turn_toward(skeleton: &Skeleton, pose: &mut Pose, bone: Bone, wanted: Quat) {
    let parent = bone.parent().unwrap_or(Bone::Root);
    let parent = rotation_of(&skeleton.world_transforms(pose)[parent.index()]);
    pose.set_limited(bone, parent.inverse() * wanted);
}

fn put_down(skeleton: &Skeleton, ground: &Ground, pose: &mut Pose, limb: Limb) {
    let foot = skeleton.world_transforms(pose)[limb.end.index()];
    let gap = -ground.depth(skeleton, pose, &limb.end.branch());
    let ankle = Vec3::from(foot.translation) - Vec3::Y * gap;
    Reach::new(skeleton, pose, limb).move_to(pose, ankle);
    turn_toward(skeleton, pose, limb.end, rotation_of(&foot));
    ground.bend_toes(skeleton, pose, limb);
}

fn two_bones(reach: Vec3, [upper, fore]: [f32; 2], elbow: Vec3) -> [Vec3; 2] {
    let distance = reach
        .length()
        .clamp((upper - fore).abs() + 1e-3, upper + fore - 1e-3);
    let along = reach.normalize_or(Vec3::NEG_Y);
    let ahead = (upper * upper - fore * fore + distance * distance) / (2.0 * distance);
    let aside = (upper * upper - ahead * ahead).max(0.0).sqrt();
    let side = elbow.reject_from_normalized(along);
    let side = side.normalize_or(along.any_orthonormal_vector());
    let joint = along * ahead + side * aside;
    [joint, along * distance - joint].map(Vec3::normalize)
}

fn frame(up: Vec3, front: Vec3) -> Quat {
    Quat::from_mat3(&Mat3::from_cols(up.cross(front), up, front)).normalize()
}

fn turned([x, twist, z]: Turn) -> Quat {
    let swing = Vec3::new(x.to_radians(), 0.0, z.to_radians());
    Quat::from_scaled_axis(swing) * Quat::from_rotation_y(twist.to_radians())
}

fn unit(direction: Direction) -> Vec3 {
    Vec3::from_array(direction).normalize()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::proportions::{MAX_SCALE, MIN_SCALE, Proportions};
    use crate::mannequin;

    fn ground(proportions: &Proportions) -> Ground {
        mannequin::ground(&mannequin::build(proportions))
    }

    fn bodies() -> [Proportions; 3] {
        let mut giant = Proportions::default();
        let mut short = Proportions::default();
        for (index, size) in giant.regions_mut().into_iter().enumerate() {
            size.length = if index % 2 == 0 { MAX_SCALE } else { MIN_SCALE };
            size.width = MAX_SCALE;
        }
        for (index, size) in short.regions_mut().into_iter().enumerate() {
            size.length = if index % 2 == 0 { MIN_SCALE } else { MAX_SCALE };
        }
        [Proportions::default(), giant, short]
    }

    #[test]
    fn every_posture_touches_the_floor_and_respects_the_limits() {
        for proportions in bodies() {
            let (skeleton, ground) = (Skeleton::new(&proportions), ground(&proportions));
            for posture in GROUPS.iter().flat_map(|(_, postures)| *postures) {
                let pose = posture.pose(&skeleton, &ground);
                let world = skeleton.world_transforms(&pose);
                let height = ground.lowest(&world, &Bone::ALL) - posture.lift;
                assert!(height.abs() < 1e-3, "{}: {height}", posture.name);
                for bone in Bone::ALL {
                    let rotation = pose.rotation(bone);
                    assert!(rotation.is_finite(), "{} {bone:?}", posture.name);
                    let kept = Limit::of(bone).constrain(rotation);
                    assert!(
                        kept.angle_between(rotation) < 0.01,
                        "{} {bone:?}",
                        posture.name
                    );
                }
            }
        }
    }

    #[test]
    fn supporting_feet_reach_the_floor() {
        let (skeleton, ground) = (Skeleton::default(), ground(&Proportions::default()));
        for posture in GROUPS.iter().flat_map(|(_, postures)| *postures) {
            let pose = posture.pose(&skeleton, &ground);
            for (limb, leg) in Limb::LEGS.into_iter().zip(&posture.legs) {
                let gap = -ground.depth(&skeleton, &pose, &limb.end.branch());
                assert!(!leg.is_down || gap < 0.005, "{}: {gap}", posture.name);
            }
        }
    }

    #[test]
    fn names_are_not_repeated() {
        let names: Vec<_> = GROUPS
            .iter()
            .flat_map(|(_, postures)| postures.iter().map(|posture| posture.name))
            .collect();
        for (index, name) in names.iter().enumerate() {
            assert!(!names[..index].contains(name), "{name}");
        }
    }

    #[test]
    fn applying_keeps_the_place_and_the_facing() {
        let (skeleton, ground) = (Skeleton::default(), ground(&Proportions::default()));
        let turn = Quat::from_rotation_y(1.2);
        let mut pose = Pose::neutral(&skeleton);
        pose.root_position += Vec3::new(1.5, 0.3, -0.7);
        pose.set_rotation(Bone::Pelvis, turn);
        for posture in GROUPS.iter().flat_map(|(_, postures)| *postures) {
            posture.apply(&skeleton, &ground, &mut pose);
            let alone = posture.pose(&skeleton, &ground);
            let moved = pose.root_position - alone.root_position;
            assert!(moved.distance(Vec3::new(1.5, 0.0, -0.7)) < 1e-4);
        }
        GROUPS[0].1[0].apply(&skeleton, &ground, &mut pose);
        let facing = pose.rotation(Bone::Pelvis) * Vec3::Z;
        assert!(facing.dot(turn * Vec3::Z) > 0.98, "{facing}");
    }
}
