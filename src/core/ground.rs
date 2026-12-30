use glam::{Affine3A, Quat, Vec3};

use crate::core::ik::{Limb, Reach};
use crate::core::limits::{Limit, hinge_angles, hinge_rotation};
use crate::core::pose::Pose;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

pub const TOUCHING: f32 = 0.002;
const PLANT_STEPS: usize = 12;
const PROGRESS: f32 = 1e-4;

#[derive(Clone, Debug)]
pub struct Ground {
    outline: Vec<Vec<Vec3>>,
}

impl Ground {
    pub fn new(outline: Vec<Vec<Vec3>>) -> Self {
        Self { outline }
    }

    pub fn points(&self, bone: Bone) -> &[Vec3] {
        &self.outline[bone.index()]
    }

    pub fn lowest(&self, world: &[Affine3A; Bone::COUNT], bones: &[Bone]) -> f32 {
        bones
            .iter()
            .flat_map(|bone| {
                let place = world[bone.index()];
                let points = self.outline[bone.index()].iter();
                points.map(move |point| place.transform_point3(*point).y)
            })
            .fold(f32::MAX, f32::min)
    }

    pub fn depth(&self, skeleton: &Skeleton, pose: &Pose, bones: &[Bone]) -> f32 {
        -self.lowest(&skeleton.world_transforms(pose), bones)
    }

    pub fn raise(&self, skeleton: &Skeleton, pose: &mut Pose) -> bool {
        let depth = self.depth(skeleton, pose, &Bone::ALL);
        if depth > TOUCHING {
            pose.root_position.y += depth;
        }
        depth > TOUCHING
    }

    pub fn rest(&self, skeleton: &Skeleton, pose: &mut Pose) {
        pose.root_position.y += self.depth(skeleton, pose, &Bone::ALL);
    }

    pub fn plant(&self, skeleton: &Skeleton, pose: &mut Pose, limb: Limb) {
        let level = rotation_of(&skeleton.world_transforms(pose)[limb.end.index()]);
        let end = limb.end.branch();
        let mut last = f32::MAX;
        for _ in 0..PLANT_STEPS {
            self.bend_toes(skeleton, pose, limb);
            let depth = self.depth(skeleton, pose, &end);
            if depth <= TOUCHING || depth > last - PROGRESS {
                return;
            }
            last = depth;
            let world = skeleton.world_transforms(pose);
            let place = Vec3::from(world[limb.end.index()].translation);
            Reach::new(skeleton, pose, limb).move_to(pose, place + Vec3::Y * depth);
            let world = skeleton.world_transforms(pose);
            let parent = rotation_of(&world[limb.lower.index()]);
            pose.set_limited(limb.end, parent.inverse() * level);
        }
    }

    pub fn bend_toes(&self, skeleton: &Skeleton, pose: &mut Pose, limb: Limb) {
        if !limb.is_leg() {
            return;
        }
        let toes = match limb.end.is_right() {
            true => Bone::ToesRight,
            false => Bone::ToesLeft,
        };
        let Limit::Hinge { flex, .. } = Limit::of(toes) else {
            return;
        };
        let world = skeleton.world_transforms(pose);
        let floor = self.lowest(&world, &[limb.end]).min(0.0) - TOUCHING;
        let foot = world[limb.end.index()];
        let supported = |angle: f32| {
            let turn: Quat = hinge_rotation(angle, 0.0);
            let place = foot * Affine3A::from_rotation_translation(turn, skeleton.offset(toes));
            let flat = place.transform_vector3(Vec3::Z).y >= 0.0;
            let mut points = self.outline[toes.index()].iter();
            flat || points.all(|point| place.transform_point3(*point).y >= floor)
        };
        let start = hinge_angles(pose.rotation(toes), flex).0;
        if supported(start) {
            return;
        }
        let (mut low, mut high) = (start, flex[0]);
        for _ in 0..12 {
            let middle = f32::midpoint(low, high);
            if supported(middle) {
                high = middle;
            } else {
                low = middle;
            }
        }
        pose.set_limited(toes, hinge_rotation(high, 0.0));
    }
}
