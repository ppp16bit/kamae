use crate::core::diagram::Inks;
use crate::core::pose::Pose;
use crate::core::proportions::Proportions;
use crate::core::skeleton::{Bone, Skeleton};

#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub pose: Pose,
    pub proportions: Proportions,
    pub inks: Option<Inks>,
}

impl Default for Figure {
    fn default() -> Self {
        Self {
            pose: Pose::neutral(&Skeleton::default()),
            proportions: Proportions::default(),
            inks: None,
        }
    }
}

impl Figure {
    pub fn set_proportions(&mut self, proportions: Proportions) {
        let before = self.lowest_ankle();
        self.proportions = proportions;
        self.pose.root_position.y += before - self.lowest_ankle();
    }

    fn lowest_ankle(&self) -> f32 {
        let world = Skeleton::new(&self.proportions).world_transforms(&self.pose);
        let height = |bone: Bone| world[bone.index()].translation.y;
        height(Bone::FootLeft).min(height(Bone::FootRight))
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    #[test]
    fn resizing_keeps_every_rotation_and_the_supporting_foot() {
        let mut figure = Figure::default();
        let bend = Quat::from_rotation_x(-1.1);
        figure.pose.set_rotation(Bone::ThighLeft, bend);
        figure.pose.set_rotation(Bone::UpperArmRight, bend);
        let start = figure.clone();
        let ground = figure.lowest_ankle();

        let mut proportions = Proportions::default();
        proportions.legs.length = 1.6;
        proportions.hips.length = 0.7;
        proportions.arms.length = 1.3;
        figure.set_proportions(proportions);
        assert!((figure.lowest_ankle() - ground).abs() < 1e-5);
        for bone in Bone::ALL {
            assert_eq!(figure.pose.rotation(bone), start.pose.rotation(bone));
        }

        figure.set_proportions(Proportions::default());
        let moved = figure.pose.root_position - start.pose.root_position;
        assert!(moved.length() < 1e-5);
    }
}
