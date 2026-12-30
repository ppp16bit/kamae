use glam::{Affine3A, Mat3, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::hand::wrap;
use crate::core::limits::mirrored;
use crate::core::pose::Pose;
use crate::core::prop::{MOST_SIZE, Prop};
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

const FIST_DEPTH: f32 = 0.30;
const PALM_DEPTH: f32 = 0.18;
const PALM_SHARE: f32 = 0.75;
const THICKEST_GRIP: f32 = 0.09;
const THINNEST_GRIP: f32 = 0.010;
const NEAR: f32 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hold {
    pub figure: usize,
    pub hand: Bone,
    position: Vec3,
    rotation: Quat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<Grasp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grasp {
    pub point: Vec3,
    pub rotation: Quat,
}

impl Hold {
    pub fn keeping(
        figure: usize,
        hand: Bone,
        world: &[Affine3A; Bone::COUNT],
        prop: &Prop,
    ) -> Self {
        let place = world[hand.index()];
        Self {
            figure,
            hand,
            position: place.inverse().transform_point3(prop.position),
            rotation: (rotation_of(&place).inverse() * prop.rotation).normalize(),
            other: None,
        }
    }

    pub fn renewed(&self, world: &[Affine3A; Bone::COUNT], prop: &Prop) -> Self {
        Self {
            other: self.other,
            ..Self::keeping(self.figure, self.hand, world, prop)
        }
    }

    pub fn turned_other(&self, world: &[Affine3A; Bone::COUNT], prop: &Prop) -> Self {
        let hand = rotation_of(&world[self.hand.counterpart().index()]);
        Self {
            other: self.other.map(|grasp| Grasp {
                rotation: (prop.rotation.inverse() * hand).normalize(),
                ..grasp
            }),
            ..*self
        }
    }

    pub fn hands(&self) -> impl Iterator<Item = Bone> {
        let other = self.other.map(|_| self.hand.counterpart());
        std::iter::once(self.hand).chain(other)
    }

    pub fn rotation(&self) -> Quat {
        self.rotation
    }

    pub fn fitting(figure: usize, hand: Bone, skeleton: &Skeleton, half: Vec3) -> Self {
        let palm = palm_direction(hand);
        let knuckles = knuckles(skeleton, hand);
        let [long, thin, _] = by_length(half);
        let position = if fits_in_a_fist(half) {
            grip_center(skeleton, hand, half)
        } else {
            knuckles * PALM_SHARE + palm * (knuckles.length() * PALM_DEPTH + half[thin])
        };
        Self {
            figure,
            hand,
            position,
            rotation: across_the_palm(long, thin, palm),
            other: None,
        }
    }

    pub fn carry(&self, world: &[Affine3A; Bone::COUNT], prop: &mut Prop) {
        let place = world[self.hand.index()];
        prop.position = place.transform_point3(self.position);
        prop.rotation = (rotation_of(&place) * self.rotation).normalize();
    }

    pub fn swapped(&self) -> Self {
        Self {
            hand: self.hand.counterpart(),
            position: self.position * Vec3::new(-1.0, 1.0, 1.0),
            rotation: mirrored(self.rotation),
            other: self.other.map(|grasp| Grasp {
                point: grasp.point * Vec3::new(-1.0, 1.0, 1.0),
                rotation: mirrored(grasp.rotation),
            }),
            ..*self
        }
    }

    pub fn without_figure(self, gone: usize) -> Option<Self> {
        (self.figure != gone).then(|| Self {
            figure: self.figure - usize::from(self.figure > gone),
            ..self
        })
    }

    pub fn limited(self, figures: usize) -> Option<Self> {
        let is_sound = self.figure < figures
            && matches!(self.hand, Bone::HandLeft | Bone::HandRight)
            && self.position.is_finite()
            && self.rotation.is_finite()
            && self.rotation.length() > 0.5
            && self.other.is_none_or(|grasp| {
                let is_near = grasp.point.is_finite() && grasp.point.length() < MOST_SIZE;
                is_near && grasp.rotation.is_finite() && grasp.rotation.length() > 0.5
            });
        is_sound.then(|| Self {
            rotation: self.rotation.normalize(),
            other: self.other.map(|grasp| Grasp {
                rotation: grasp.rotation.normalize(),
                ..grasp
            }),
            ..self
        })
    }
}

pub fn fits_in_a_fist(half: Vec3) -> bool {
    let [_, _, middle] = by_length(half);
    half[middle] * 2.0 <= THICKEST_GRIP
}

pub fn close_around(skeleton: &Skeleton, pose: &mut Pose, hand: Bone, half: Vec3) {
    let center = grip_center(skeleton, hand, half);
    wrap(skeleton, pose, hand, center, grip_radius(half));
}

pub fn contact(skeleton: &Skeleton, hand: Bone, half: Vec3) -> Vec3 {
    if fits_in_a_fist(half) {
        return grip_center(skeleton, hand, half);
    }
    let knuckles = knuckles(skeleton, hand);
    knuckles * PALM_SHARE + palm_direction(hand) * knuckles.length() * PALM_DEPTH
}

pub fn longest_axis(half: Vec3) -> usize {
    by_length(half)[0]
}

fn grip_radius(half: Vec3) -> f32 {
    let [_, thin, middle] = by_length(half);
    (half[thin] + half[middle]) / 2.0
}

fn grip_center(skeleton: &Skeleton, hand: Bone, half: Vec3) -> Vec3 {
    let [_, thin, _] = by_length(half);
    let knuckles = knuckles(skeleton, hand);
    let depth = knuckles.length() * PALM_DEPTH + half[thin].max(THINNEST_GRIP);
    knuckles + palm_direction(hand) * depth
}

pub fn is_at_hand(
    skeleton: &Skeleton,
    world: &[Affine3A; Bone::COUNT],
    hand: Bone,
    prop: &Prop,
    half: Vec3,
) -> bool {
    let knuckles = knuckles(skeleton, hand);
    let grip = knuckles + palm_direction(hand) * knuckles.length() * FIST_DEPTH;
    let grip = world[hand.index()].transform_point3(grip);
    let inside = prop.place().inverse().transform_point3(grip).abs();
    inside.cmple(half + NEAR).all()
}

fn knuckles(skeleton: &Skeleton, hand: Bone) -> Vec3 {
    let middle = match hand.is_right() {
        true => Bone::MiddleBaseRight,
        false => Bone::MiddleBaseLeft,
    };
    skeleton.offset(middle)
}

fn palm_direction(hand: Bone) -> Vec3 {
    if hand.is_right() {
        Vec3::X
    } else {
        Vec3::NEG_X
    }
}

fn by_length(half: Vec3) -> [usize; 3] {
    let mut axes = [1, 0, 2];
    axes.sort_by(|a, b| half[*b].total_cmp(&half[*a]));
    let [long, middle, thin] = axes;
    [long, thin, middle]
}

fn across_the_palm(long: usize, thin: usize, palm: Vec3) -> Quat {
    let mut columns = [Vec3::ZERO; 3];
    columns[long] = Vec3::Z;
    columns[thin] = palm;
    let middle = 3 - long - thin;
    columns[middle] = columns[(middle + 1) % 3].cross(columns[(middle + 2) % 3]);
    Quat::from_mat3(&Mat3::from_cols(columns[0], columns[1], columns[2]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::prop::Shape;

    fn stick() -> Prop {
        let mut prop = Prop::new(Shape::Cylinder);
        prop.size = Vec3::new(0.03, 0.9, 0.03);
        prop
    }

    fn same_place(one: &Prop, other: &Prop) -> bool {
        one.position.distance(other.position) < 1e-4
            && one.rotation.angle_between(other.rotation) < 2e-3
    }

    #[test]
    fn a_held_prop_moves_as_one_piece_with_the_hand() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        let mut prop = stick();
        prop.rotation = Quat::from_rotation_z(0.6);
        let start = prop.clone();
        let world = skeleton.world_transforms(&pose);
        let hold = Hold::keeping(0, Bone::HandLeft, &world, &prop);
        hold.carry(&world, &mut prop);
        assert!(same_place(&prop, &start));

        pose.set_limited(Bone::UpperArmLeft, Quat::from_rotation_x(-1.2));
        pose.set_limited(Bone::HandLeft, Quat::from_rotation_z(0.4));
        let moved = skeleton.world_transforms(&pose);
        hold.carry(&moved, &mut prop);
        assert!(prop.position.distance(start.position) > 0.2);
        let seen_from_hand = |world: &[Affine3A; Bone::COUNT], prop: &Prop| {
            let tip = prop.place().transform_point3(Vec3::Y * 0.45);
            world[Bone::HandLeft.index()]
                .inverse()
                .transform_point3(tip)
        };
        let gap = seen_from_hand(&world, &start) - seen_from_hand(&moved, &prop);
        assert!(gap.length() < 1e-4);
    }

    #[test]
    fn fitting_puts_a_stick_across_the_fist_and_a_box_against_the_palm() {
        let skeleton = Skeleton::default();
        let world = skeleton.world_transforms(&Pose::neutral(&skeleton));
        for hand in [Bone::HandLeft, Bone::HandRight] {
            let place = world[hand.index()];
            let mut prop = stick();
            assert!(!is_at_hand(&skeleton, &world, hand, &prop, prop.size / 2.0));
            let hold = Hold::fitting(0, hand, &skeleton, prop.size / 2.0);
            hold.carry(&world, &mut prop);
            assert!(is_at_hand(&skeleton, &world, hand, &prop, prop.size / 2.0));
            let ahead = place.transform_vector3(Vec3::Z);
            assert!(prop.direction(1).distance(ahead) < 1e-3);

            let mut prop = Prop::new(Shape::Box);
            prop.size = Vec3::new(0.3, 0.4, 0.2);
            assert!(!fits_in_a_fist(prop.size / 2.0));
            let hold = Hold::fitting(0, hand, &skeleton, prop.size / 2.0);
            hold.carry(&world, &mut prop);
            let inside = place.inverse().transform_point3(prop.position);
            let gap = inside.dot(palm_direction(hand)) - 0.1;
            assert!((0.010..0.025).contains(&gap), "{gap}");
        }
    }

    #[test]
    fn swapping_hands_mirrors_the_place_and_twice_gives_it_back() {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        pose.root_position.x = 0.0;
        pose.set_limited(Bone::UpperArmLeft, Quat::from_rotation_x(-1.0));
        let mut prop = stick();
        prop.position = Vec3::new(0.3, 1.1, 0.4);
        prop.rotation = Quat::from_rotation_z(0.5);
        let world = skeleton.world_transforms(&pose);
        let hold = Hold::keeping(0, Bone::HandLeft, &world, &prop);
        let mut other = prop.clone();
        let world = skeleton.world_transforms(&pose.mirrored());
        hold.swapped().carry(&world, &mut other);
        assert_eq!(hold.swapped().hand, Bone::HandRight);
        let flip = Vec3::new(-1.0, 1.0, 1.0);
        assert!(other.position.distance(prop.position * flip) < 1e-4);
        assert!(other.direction(1).distance(prop.direction(1) * flip) < 1e-3);
        assert_eq!(hold.swapped().swapped(), hold);
    }
}
