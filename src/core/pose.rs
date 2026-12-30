use std::collections::BTreeMap;

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::hand::Grip;
use crate::core::limits::{Limit, mirrored};
use crate::core::skeleton::{ANKLE_HEIGHT, Bone, Skeleton};

const STILL: f32 = 1e-3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "SavedPose", try_from = "SavedPose")]
pub struct Pose {
    pub root_position: Vec3,
    rotations: [Quat; Bone::COUNT],
}

#[derive(Serialize, Deserialize)]
struct SavedPose {
    root_position: Vec3,
    rotations: BTreeMap<Bone, Quat>,
}

impl From<Pose> for SavedPose {
    fn from(pose: Pose) -> Self {
        Self {
            root_position: pose.root_position,
            rotations: Bone::ALL.into_iter().zip(pose.rotations).collect(),
        }
    }
}

impl TryFrom<SavedPose> for Pose {
    type Error = String;

    fn try_from(saved: SavedPose) -> Result<Self, String> {
        let mut pose = Self {
            root_position: saved.root_position,
            rotations: [Quat::IDENTITY; Bone::COUNT],
        };
        for (bone, rotation) in saved.rotations {
            if !rotation.is_finite() || rotation.length() < 0.5 {
                return Err(format!("rotação inválida em {bone:?}"));
            }
            pose.set_rotation(bone, rotation.normalize());
        }
        if !pose.root_position.is_finite() {
            return Err("posição inválida".to_owned());
        }
        Ok(pose)
    }
}

impl Pose {
    pub fn neutral(skeleton: &Skeleton) -> Self {
        let mut pose = Self {
            root_position: Vec3::ZERO,
            rotations: [Quat::IDENTITY; Bone::COUNT],
        };
        let sides = {
            use Bone::*;
            [
                (
                    1.0,
                    [UpperArmLeft, ForearmLeft, HandLeft],
                    [ThighLeft, FootLeft],
                ),
                (
                    -1.0,
                    [UpperArmRight, ForearmRight, HandRight],
                    [ThighRight, FootRight],
                ),
            ]
        };
        for (side, [upper_arm, forearm, hand], [thigh, foot]) in sides {
            let sideways = |degrees: f32| Quat::from_rotation_z((side * degrees).to_radians());
            let twist = |degrees: f32| Quat::from_rotation_y((side * degrees).to_radians());
            let forward = |degrees: f32| Quat::from_rotation_x((-degrees).to_radians());

            pose.set_rotation(upper_arm, sideways(11.0));
            pose.set_rotation(forearm, forward(14.0));
            Grip::Relaxed.apply(&mut pose, hand);

            let leg = sideways(4.0) * twist(8.0);
            pose.set_rotation(thigh, leg);
            pose.set_rotation(foot, leg.inverse() * twist(8.0));
        }
        let ankle = skeleton.world_transforms(&pose)[Bone::FootLeft.index()].translation;
        pose.root_position.y = ANKLE_HEIGHT - ankle.y;
        pose
    }

    pub fn is_near(&self, other: &Self) -> bool {
        self.root_position.distance(other.root_position) < STILL
            && Bone::ALL
                .iter()
                .all(|bone| self.rotation(*bone).angle_between(other.rotation(*bone)) < STILL)
    }

    pub fn mirrored(&self) -> Self {
        Self {
            root_position: self.root_position,
            rotations: Bone::ALL.map(|bone| mirrored(self.rotation(bone.counterpart()))),
        }
    }

    pub fn rotation(&self, bone: Bone) -> Quat {
        self.rotations[bone.index()]
    }

    pub fn set_limited(&mut self, bone: Bone, rotation: Quat) {
        self.set_rotation(bone, Limit::of(bone).constrain(rotation));
    }

    pub fn set_rotation(&mut self, bone: Bone, rotation: Quat) {
        self.rotations[bone.index()] = rotation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirroring_reflects_every_joint_and_twice_gives_back_the_pose() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        pose.root_position = Vec3::new(0.2, 0.8, 0.1);
        for (index, bone) in Bone::ALL.into_iter().enumerate() {
            let turn = Quat::from_scaled_axis(Vec3::new(0.3, 0.1 * index as f32, -0.2));
            pose.set_limited(bone, pose.rotation(bone) * turn);
        }
        let mirrored = pose.mirrored();
        let before = skeleton.world_transforms(&pose);
        let after = skeleton.world_transforms(&mirrored);
        let flip = Vec3::new(-1.0, 1.0, 1.0);
        let place = pose.root_position;
        for bone in Bone::ALL {
            let point = Vec3::new(0.01, -0.03, 0.02);
            let other = before[bone.counterpart().index()].transform_point3(point * flip);
            let expected = (other - place) * flip + place;
            let reached = after[bone.index()].transform_point3(point);
            assert!(reached.distance(expected) < 1e-5, "{bone:?}");
        }
        assert_ne!(mirrored, pose);
        assert_eq!(mirrored.mirrored(), pose);
    }

    #[test]
    fn neutral_pose_is_symmetric_and_stands_on_flat_feet() {
        let skeleton = Skeleton::default();
        let world = skeleton.world_transforms(&Pose::neutral(&skeleton));
        for left in Bone::ClavicleLeft
            .branch()
            .into_iter()
            .chain(Bone::ThighLeft.branch())
        {
            let right = left.counterpart();
            let left = Vec3::from(world[left.index()].translation);
            let right = Vec3::from(world[right.index()].translation);
            assert!(left.x > 0.0, "a esquerda do personagem fica em +X");
            assert!(left.distance(right * Vec3::new(-1.0, 1.0, 1.0)) < 1e-5);
        }
        for foot in [Bone::FootLeft, Bone::FootRight] {
            let foot = world[foot.index()];
            assert!((foot.translation.y - ANKLE_HEIGHT).abs() < 1e-5);
            assert!(foot.transform_vector3(Vec3::Y).distance(Vec3::Y) < 1e-5);
        }
    }
}
