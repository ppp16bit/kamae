use std::f32::consts::PI;

use glam::{Affine3A, Mat3, Quat, Vec3};

use crate::core::limits::{Limit, hinge_angles, hinge_rotation};
use crate::core::pose::Pose;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

const MAX_BEND: f32 = 150.0 * PI / 180.0;
pub const FASTEST_TURN: f32 = 0.25;
const SWIVEL_COST: f32 = 0.02;
const REACHED: f32 = 1e-3;
const WORTHWHILE: f32 = 1e-4;
const SWIVEL_REACH: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limb {
    pub upper: Bone,
    pub lower: Bone,
    pub end: Bone,
    bend: f32,
}

impl Limb {
    pub const LEGS: [Self; 2] = [
        Self::leg(Bone::ThighLeft, Bone::ShinLeft, Bone::FootLeft),
        Self::leg(Bone::ThighRight, Bone::ShinRight, Bone::FootRight),
    ];
    pub const ARMS: [Self; 2] = [
        Self::arm(Bone::UpperArmLeft, Bone::ForearmLeft, Bone::HandLeft),
        Self::arm(Bone::UpperArmRight, Bone::ForearmRight, Bone::HandRight),
    ];

    const fn arm(upper: Bone, lower: Bone, end: Bone) -> Self {
        Self {
            upper,
            lower,
            end,
            bend: -1.0,
        }
    }

    const fn leg(upper: Bone, lower: Bone, end: Bone) -> Self {
        Self {
            upper,
            lower,
            end,
            bend: 1.0,
        }
    }

    pub fn all() -> impl Iterator<Item = Self> {
        Self::ARMS.into_iter().chain(Self::LEGS)
    }

    pub fn containing(bone: Bone) -> Option<Self> {
        Self::all().find(|limb| [limb.upper, limb.lower, limb.end].contains(&bone))
    }

    pub fn is_leg(&self) -> bool {
        self.bend > 0.0
    }
}

pub struct Reach {
    limb: Limb,
    base: Affine3A,
    pub shoulder: Vec3,
    upper_length: f32,
    lower_length: f32,
    pub direction: Vec3,
    pub pole: Vec3,
    pub distance: f32,
    twist: f32,
}

struct Solution {
    upper: Quat,
    lower: Quat,
    end: Vec3,
}

impl Reach {
    pub fn new(skeleton: &Skeleton, pose: &Pose, limb: Limb) -> Self {
        let world = skeleton.world_transforms(pose);
        let upper = world[limb.upper.index()];
        let shoulder = Vec3::from(upper.translation);
        let end = Vec3::from(world[limb.end.index()].translation);
        let along = rotation_of(&upper) * Vec3::NEG_Y;
        let direction = (end - shoulder).normalize_or(along);
        let front = rotation_of(&upper) * Vec3::Z * limb.bend;
        let parent = limb.upper.parent().unwrap_or(Bone::Root);
        Self {
            limb,
            base: world[parent.index()] * Affine3A::from_translation(skeleton.offset(limb.upper)),
            shoulder,
            upper_length: skeleton.offset(limb.lower).length(),
            lower_length: skeleton.offset(limb.end).length(),
            direction,
            pole: front.reject_from_normalized(direction).normalize(),
            distance: end.distance(shoulder),
            twist: hinge_angles(pose.rotation(limb.lower), [0.0; 2]).1,
        }
    }

    pub fn longest(&self) -> f32 {
        self.upper_length + self.lower_length
    }

    fn shortest(&self) -> f32 {
        let (a, b) = (self.upper_length, self.lower_length);
        (a * a + b * b + 2.0 * a * b * MAX_BEND.cos()).sqrt()
    }

    pub fn elbow_handle(&self, angle: f32, gap: f32) -> Vec3 {
        let (a, b, d) = (self.upper_length, self.lower_length, self.distance);
        let along = (a * a + d * d - b * b) / (2.0 * d.max(1e-4));
        let away = (a * a - along * along).max(0.0).sqrt();
        let pole = Quat::from_axis_angle(self.direction, angle) * self.pole;
        self.shoulder + self.direction * along + pole * (away + gap)
    }

    pub fn move_to(&self, pose: &mut Pose, target: Vec3) {
        let offset = target - self.shoulder;
        let shortfall = (self.shortest() - offset.length()).max(0.0);
        let direction = (offset + self.direction * shortfall).normalize_or(self.direction);
        let pole = Quat::from_rotation_arc(self.direction, direction) * self.pole;
        let target = self.shoulder + offset.clamp_length_max(self.longest());
        let distance = target.distance(self.shoulder);
        let best = self.best_swivel(direction, distance, pole);
        if best.end.distance(target) < REACHED {
            self.apply(pose, &best);
        } else {
            self.approach(pose, &best, target);
        }
    }

    fn approach(&self, pose: &mut Pose, best: &Solution, target: Vec3) {
        let (upper, lower) = (
            pose.rotation(self.limb.upper),
            pose.rotation(self.limb.lower),
        );
        let turn = upper
            .angle_between(best.upper)
            .max(lower.angle_between(best.lower));
        let largest = FASTEST_TURN / turn.max(FASTEST_TURN);
        let mut nearest = self.end_of(upper, lower).distance(target) - WORTHWHILE;
        for share in [1.0, 0.5, 0.25, 0.12, 0.06].map(|share| share * largest) {
            let upper = Limit::of(self.limb.upper).constrain(upper.slerp(best.upper, share));
            let lower = Limit::of(self.limb.lower).constrain(lower.slerp(best.lower, share));
            let end = self.end_of(upper, lower);
            if end.distance(target) < nearest {
                nearest = end.distance(target);
                self.apply(pose, &Solution { upper, lower, end });
            }
        }
    }

    fn end_of(&self, upper: Quat, lower: Quat) -> Vec3 {
        let base = rotation_of(&self.base);
        let elbow = self.shoulder + base * upper * Vec3::NEG_Y * self.upper_length;
        elbow + base * upper * lower * Vec3::NEG_Y * self.lower_length
    }

    pub fn swivel_to(&self, pose: &mut Pose, angle: f32) {
        let pole = Quat::from_axis_angle(self.direction, angle) * self.pole;
        let best = self.best_swivel(self.direction, self.distance, pole);
        self.apply(pose, &best);
    }

    fn apply(&self, pose: &mut Pose, solution: &Solution) {
        pose.set_rotation(self.limb.upper, solution.upper);
        pose.set_rotation(self.limb.lower, solution.lower);
    }

    fn best_swivel(&self, direction: Vec3, distance: f32, pole: Vec3) -> Solution {
        let distance = distance.clamp(self.shortest(), self.longest());
        let target = self.shoulder + direction * distance;
        let solve = |angle: f32| {
            let pole = Quat::from_axis_angle(direction, angle) * pole;
            self.solve(direction, distance, pole)
        };
        let cost =
            |angle: f32| solve(angle).end.distance(target) / distance + SWIVEL_COST * angle.abs();
        if cost(0.0) < 2e-4 {
            return solve(0.0);
        }
        solve(minimize([-SWIVEL_REACH, SWIVEL_REACH], 0.0, cost))
    }

    fn solve(&self, direction: Vec3, distance: f32, pole: Vec3) -> Solution {
        let (a, b, d) = (self.upper_length, self.lower_length, distance);
        let cos_shoulder = ((a * a + d * d - b * b) / (2.0 * a * d)).clamp(-1.0, 1.0);
        let sin_shoulder = (1.0 - cos_shoulder * cos_shoulder).sqrt();
        let inner = ((a * a + b * b - d * d) / (2.0 * a * b)).clamp(-1.0, 1.0);
        let flex = self.limb.bend * (PI - inner.acos());

        let y = -(direction * cos_shoulder + pole * sin_shoulder);
        let z = (pole * cos_shoulder - direction * sin_shoulder) * self.limb.bend;
        let upper_world = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));

        let base = rotation_of(&self.base);
        let upper = Limit::of(self.limb.upper).constrain(base.inverse() * upper_world);
        let lower = Limit::of(self.limb.lower).constrain(hinge_rotation(flex, self.twist));
        Solution {
            upper,
            lower,
            end: self.end_of(upper, lower),
        }
    }
}

pub fn minimize(range: [f32; 2], start: f32, cost: impl Fn(f32) -> f32) -> f32 {
    const SAMPLES: usize = 48;
    let step = (range[1] - range[0]) / SAMPLES as f32;
    let mut best = (start, cost(start));
    let consider = |angle: f32, best: &mut (f32, f32)| {
        let angle = angle.clamp(range[0], range[1]);
        let candidate = cost(angle);
        if candidate < best.1 {
            *best = (angle, candidate);
        }
    };
    for sample in 0..=SAMPLES {
        consider(range[0] + step * sample as f32, &mut best);
    }
    let mut step = step;
    while step > 1e-4 {
        step /= 2.0;
        let center = best.0;
        consider(center - step, &mut best);
        consider(center + step, &mut best);
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(skeleton: &Skeleton, pose: &Pose, limb: Limb) -> Vec3 {
        skeleton.world_transforms(pose)[limb.end.index()]
            .translation
            .into()
    }

    fn limb(bone: Bone) -> Limb {
        Limb::containing(bone).unwrap()
    }

    #[test]
    fn staying_in_place_keeps_the_pose() {
        let skeleton = Skeleton::default();
        let start = Pose::neutral(&skeleton);
        for bone in [
            Bone::HandLeft,
            Bone::HandRight,
            Bone::FootLeft,
            Bone::FootRight,
        ] {
            let limb = limb(bone);
            let mut pose = start.clone();
            Reach::new(&skeleton, &pose, limb).move_to(&mut pose, end(&skeleton, &start, limb));
            for part in [limb.upper, limb.lower] {
                let change = pose.rotation(part).angle_between(start.rotation(part));
                assert!(change < 0.01, "{part:?} girou {change}");
            }
        }
    }

    #[test]
    fn reaches_comfortable_targets() {
        let skeleton = Skeleton::default();
        for (bone, offset) in [
            (Bone::HandLeft, Vec3::new(0.0, 0.3, 0.3)),
            (Bone::HandRight, Vec3::new(0.2, 0.5, 0.35)),
            (Bone::HandLeft, Vec3::new(0.2, 0.9, 0.1)),
            (Bone::FootLeft, Vec3::new(0.0, 0.4, 0.3)),
            (Bone::FootRight, Vec3::new(-0.2, 0.2, -0.1)),
        ] {
            let mut pose = Pose::neutral(&skeleton);
            let target = end(&skeleton, &pose, limb(bone)) + offset;
            Reach::new(&skeleton, &pose, limb(bone)).move_to(&mut pose, target);
            let miss = end(&skeleton, &pose, limb(bone)).distance(target);
            assert!(miss < 0.003, "{bone:?} {offset} errou por {miss}");
        }
    }

    #[test]
    fn far_targets_stretch_the_limb_towards_them() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        let limb = limb(Bone::HandLeft);
        let reach = Reach::new(&skeleton, &pose, limb);
        reach.move_to(&mut pose, reach.shoulder + Vec3::new(1.0, 0.3, 1.0) * 5.0);
        let arm = end(&skeleton, &pose, limb) - reach.shoulder;
        assert!((arm.length() - reach.longest()).abs() < 1e-3);
        assert!(arm.angle_between(Vec3::new(1.0, 0.3, 1.0)) < 0.01);
    }

    #[test]
    fn degenerate_targets_stay_finite() {
        let skeleton = Skeleton::default();
        for bone in [Bone::HandLeft, Bone::FootRight] {
            let mut pose = Pose::neutral(&skeleton);
            let reach = Reach::new(&skeleton, &pose, limb(bone));
            for target in [
                reach.shoulder,
                reach.shoulder - reach.direction,
                reach.shoulder + reach.direction * 1e-7,
            ] {
                reach.move_to(&mut pose, target);
                assert!(end(&skeleton, &pose, limb(bone)).is_finite());
            }
        }
    }

    #[test]
    fn swivel_moves_the_elbow_and_keeps_the_hand() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        let limb = limb(Bone::HandLeft);
        let target = end(&skeleton, &pose, limb) + Vec3::new(0.0, 0.3, 0.3);
        Reach::new(&skeleton, &pose, limb).move_to(&mut pose, target);
        let elbow = |pose: &Pose| skeleton.world_transforms(pose)[limb.lower.index()].translation;
        let before = elbow(&pose);
        Reach::new(&skeleton, &pose, limb).swivel_to(&mut pose, 0.6);
        assert!(end(&skeleton, &pose, limb).distance(target) < 0.003);
        assert!(elbow(&pose).distance(before) > 0.05);
    }
}
