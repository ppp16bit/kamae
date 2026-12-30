use std::f32::consts::{PI, TAU};

use glam::{Affine3A, Mat3, Quat, Vec3};

use crate::core::gesture::face;
use crate::core::hold::{Grasp, Hold, contact, fits_in_a_fist, longest_axis};
use crate::core::ik::{Limb, Reach, minimize};
use crate::core::limits::Limit;
use crate::core::pose::Pose;
use crate::core::prop::Prop;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

pub const CLOSE: f32 = 0.004;
pub const LOW: f32 = 0.45;
pub const HIGH: f32 = 0.10;
const TOUCHING: f32 = 5e-4;
const ARM_STEPS: usize = 16;
const PULLS: usize = 12;
const ROLL_COST: f32 = 0.3;
const HAND_WIDTH: f32 = 0.095;
const SHORTEST_STICK: f32 = 0.20;
const MARGIN: f32 = 0.03;
const ROLLS: usize = 12;
const GAP_COST: f32 = 20.0;
const BEND_COST: f32 = 0.3;
const FLIP_COST: f32 = 0.6;
const TORSO_DEPTH: f32 = 0.16;

pub fn is_stick(half: Vec3) -> bool {
    fits_in_a_fist(half) && half.max_element() * 2.0 >= SHORTEST_STICK
}

pub fn join(skeleton: &Skeleton, pose: &mut Pose, hold: &Hold, prop: &mut Prop, half: Vec3) -> f32 {
    let Some(grasp) = hold.other else {
        return 0.0;
    };
    let main = arm(hold.hand);
    let mut gap = Vec3::ZERO;
    for _ in 0..PULLS {
        gap = place_hand(skeleton, pose, hold.hand.counterpart(), &grasp, prop, half);
        if gap.length() < CLOSE {
            break;
        }
        let hand = skeleton.world_transforms(pose)[main.end.index()];
        let wrist = Vec3::from(hand.translation) + gap;
        Reach::new(skeleton, pose, main).move_to(pose, wrist);
        face(skeleton, pose, main.end, rotation_of(&hand));
        hold.carry(&skeleton.world_transforms(pose), prop);
    }
    gap.length()
}

pub fn place_other(skeleton: &Skeleton, pose: &mut Pose, hold: &Hold, prop: &Prop, half: Vec3) {
    if let Some(grasp) = hold.other {
        place_hand(skeleton, pose, hold.hand.counterpart(), &grasp, prop, half);
    }
}

pub fn other_gap(skeleton: &Skeleton, pose: &Pose, hold: &Hold, prop: &Prop, half: Vec3) -> f32 {
    let Some(grasp) = hold.other else {
        return 0.0;
    };
    let hand = hold.hand.counterpart();
    let local = contact(skeleton, hand, half);
    let palm = skeleton.world_transforms(pose)[hand.index()].transform_point3(local);
    palm.distance(prop.place().transform_point3(grasp.point))
}

pub fn pair(
    skeleton: &Skeleton,
    pose: &mut Pose,
    mut hold: Hold,
    prop: &mut Prop,
    half: Vec3,
) -> Hold {
    let (mut grasp, mut gap) = best_grasp(skeleton, pose, &hold, prop, half);
    if gap > CLOSE {
        bring_to_the_chest(skeleton, pose, &hold, prop, half, LOW);
        (grasp, gap) = best_grasp(skeleton, pose, &hold, prop, half);
    }
    hold.other = Some(grasp);
    if gap > CLOSE {
        join(skeleton, pose, &hold, prop, half);
    }
    hold
}

pub fn slid(
    hold: &Hold,
    world: &[Affine3A; Bone::COUNT],
    skeleton: &Skeleton,
    prop: &Prop,
    half: Vec3,
    along: f32,
) -> Hold {
    let Some(mut grasp) = hold.other else {
        return *hold;
    };
    let long = longest_axis(half);
    let main = main_point(hold, world, skeleton, prop, half)[long];
    let side = if along < main { -1.0 } else { 1.0 };
    let clear = main + side * (along - main).abs().max(HAND_WIDTH);
    let most = (half[long] - MARGIN).max(0.0);
    let inside = clear.clamp(-most, most);
    grasp.point[long] = if (inside - main).abs() < HAND_WIDTH * 0.9 {
        (main - side * HAND_WIDTH).clamp(-most, most)
    } else {
        inside
    };
    let mut slid = *hold;
    slid.other = Some(grasp);
    slid
}

fn arm(hand: Bone) -> Limb {
    Limb::ARMS[usize::from(hand.is_right())]
}

fn main_point(
    hold: &Hold,
    world: &[Affine3A; Bone::COUNT],
    skeleton: &Skeleton,
    prop: &Prop,
    half: Vec3,
) -> Vec3 {
    let point = world[hold.hand.index()].transform_point3(contact(skeleton, hold.hand, half));
    prop.place().inverse().transform_point3(point)
}

fn place_hand(
    skeleton: &Skeleton,
    pose: &mut Pose,
    hand: Bone,
    grasp: &Grasp,
    prop: &Prop,
    half: Vec3,
) -> Vec3 {
    let limb = arm(hand);
    let limit = Limit::of(hand);
    let forearm = Limit::of(limb.lower);
    let local = contact(skeleton, hand, half);
    let target = prop.place().transform_point3(grasp.point);
    let axis = Vec3::AXES[longest_axis(half)];
    let rolls = fits_in_a_fist(half);
    let mut gap = Vec3::ZERO;
    for step in 0..=ARM_STEPS {
        let world = skeleton.world_transforms(pose);
        let still = rotation_of(&world[limb.lower.index()]);
        let elbow = pose.rotation(limb.lower);
        let solve = |roll: f32| {
            let turned = Quat::from_axis_angle(axis, roll) * grasp.rotation;
            let wanted = still.inverse() * prop.rotation * turned;
            let twist = 2.0 * wanted.y.atan2(wanted.w);
            let twist = Quat::from_rotation_y((twist + PI).rem_euclid(TAU) - PI);
            let elbow = forearm.constrain(elbow * twist);
            let wanted = (elbow.inverse() * pose.rotation(limb.lower)) * wanted;
            let bent = limit.constrain(wanted);
            (
                elbow,
                bent,
                bent.angle_between(wanted) + ROLL_COST * roll.abs(),
            )
        };
        let roll = if rolls && solve(0.0).2 > 1e-3 {
            minimize([-PI, PI], 0.0, |roll| solve(roll).2)
        } else {
            0.0
        };
        let (elbow, bent, _) = solve(roll);
        let fore = still * pose.rotation(limb.lower).inverse() * elbow;
        pose.set_rotation(limb.lower, elbow);
        pose.set_rotation(hand, bent);
        let palm = fore * pose.rotation(hand) * local;
        let wrist = Vec3::from(world[hand.index()].translation);
        gap = wrist + palm - target;
        if gap.length() < TOUCHING || step == ARM_STEPS {
            break;
        }
        Reach::new(skeleton, pose, limb).move_to(pose, target - palm);
    }
    gap
}

fn best_grasp(
    skeleton: &Skeleton,
    pose: &mut Pose,
    hold: &Hold,
    prop: &Prop,
    half: Vec3,
) -> (Grasp, f32) {
    let hand = hold.hand.counterpart();
    let world = skeleton.world_transforms(pose);
    let candidates = if is_stick(half) {
        beside(skeleton, &world, hold, prop, half)
    } else {
        vec![(opposite(skeleton, &world, hold, prop, half), 0.0)]
    };
    let mut best: Option<(f32, Grasp, f32, Pose)> = None;
    for (grasp, cost) in candidates {
        let mut tried = pose.clone();
        let gap = place_hand(skeleton, &mut tried, hand, &grasp, prop, half).length();
        let turned = rotation_of(&skeleton.world_transforms(&tried)[hand.index()]);
        let twisted = turned.angle_between(prop.rotation * grasp.rotation);
        let bend = tried.rotation(hand).angle_between(Quat::IDENTITY);
        let cost = cost + GAP_COST * gap + twisted + BEND_COST * bend;
        if best.as_ref().is_none_or(|best| cost < best.0) {
            best = Some((cost, grasp, gap, tried));
        }
    }
    let Some((_, grasp, gap, tried)) = best else {
        return (opposite(skeleton, &world, hold, prop, half), f32::INFINITY);
    };
    *pose = tried;
    (grasp, gap)
}

fn beside(
    skeleton: &Skeleton,
    world: &[Affine3A; Bone::COUNT],
    hold: &Hold,
    prop: &Prop,
    half: Vec3,
) -> Vec<(Grasp, f32)> {
    let long = longest_axis(half);
    let axis = Vec3::AXES[long];
    let main = main_point(hold, world, skeleton, prop, half)[long];
    let most = half[long] - MARGIN;
    let same = Hold::fitting(0, hold.hand.counterpart(), skeleton, half)
        .rotation()
        .inverse();
    let main_hand = prop.rotation.inverse() * rotation_of(&world[hold.hand.index()]);
    let agrees = (main_hand * Vec3::Z).dot(axis) >= 0.0;
    let flip = Quat::from_axis_angle(axis.any_orthonormal_vector(), PI);
    let mut candidates = Vec::new();
    for side in [-1.0, 1.0] {
        let along = main + side * HAND_WIDTH;
        if along.abs() > most {
            continue;
        }
        for flipped in [false, true] {
            let facing = if flipped { flip * same } else { same };
            let cost = if flipped == agrees { FLIP_COST } else { 0.0 };
            for step in 0..ROLLS {
                let roll = Quat::from_axis_angle(axis, TAU * step as f32 / ROLLS as f32);
                let grasp = Grasp {
                    point: axis * along,
                    rotation: roll * facing,
                };
                candidates.push((grasp, cost));
            }
        }
    }
    candidates
}

fn opposite(
    skeleton: &Skeleton,
    world: &[Affine3A; Bone::COUNT],
    hold: &Hold,
    prop: &Prop,
    half: Vec3,
) -> Grasp {
    let hand = prop.rotation.inverse() * rotation_of(&world[hold.hand.index()]);
    let inward = if hold.hand.is_right() {
        Vec3::X
    } else {
        Vec3::NEG_X
    };
    let palm = hand * inward;
    let across = Vec3::AXES[palm.abs().max_position()];
    let reflect = |v: Vec3| v - across * 2.0 * v.dot(across);
    let columns = Vec3::AXES.map(|axis| reflect(hand * (axis * Vec3::new(-1.0, 1.0, 1.0))));
    Grasp {
        point: reflect(main_point(hold, world, skeleton, prop, half)),
        rotation: Quat::from_mat3(&Mat3::from_cols(columns[0], columns[1], columns[2])),
    }
}

pub fn bring_to_the_chest(
    skeleton: &Skeleton,
    pose: &mut Pose,
    hold: &Hold,
    prop: &mut Prop,
    half: Vec3,
    drop: f32,
) {
    let limb = arm(hold.hand);
    for _ in 0..ARM_STEPS {
        let world = skeleton.world_transforms(pose);
        let [left, right] = Limb::ARMS.map(|arm| Vec3::from(world[arm.upper.index()].translation));
        let chest = rotation_of(&world[Bone::Chest.index()]);
        let facing = chest * Quat::from_rotation_x(-PI / 2.0);
        face(skeleton, pose, limb.end, facing);
        hold.carry(&skeleton.world_transforms(pose), prop);
        let world = skeleton.world_transforms(pose);
        let wrist = Vec3::from(world[limb.end.index()].translation);
        let ahead = prop.rotation.inverse() * chest * Vec3::Z;
        let depth = ahead.abs().dot(half);
        let longest = Reach::new(skeleton, pose, limb).longest();
        let center = chest.inverse() * (prop.position - wrist);
        let offset = Vec3::new(
            -center.x,
            -drop * longest,
            (0.5 * longest).max(TORSO_DEPTH + depth - center.z),
        );
        let target = left.midpoint(right) + chest * offset;
        if wrist.distance(target) < CLOSE {
            break;
        }
        Reach::new(skeleton, pose, limb).move_to(pose, target);
    }
    hold.carry(&skeleton.world_transforms(pose), prop);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::hold::close_around;
    use crate::core::prop::Shape;

    fn paired(shape: Shape, size: Vec3, hand: Bone) -> (Skeleton, Pose, Prop) {
        let skeleton = Skeleton::default();
        let mut pose = Pose::neutral(&skeleton);
        let mut prop = Prop::new(shape);
        prop.size = size;
        let half = size / 2.0;
        if fits_in_a_fist(half) {
            close_around(&skeleton, &mut pose, hand, half);
        }
        let hold = Hold::fitting(0, hand, &skeleton, half);
        hold.carry(&skeleton.world_transforms(&pose), &mut prop);
        prop.hold = Some(pair(&skeleton, &mut pose, hold, &mut prop, half));
        (skeleton, pose, prop)
    }

    fn gap_of(skeleton: &Skeleton, pose: &Pose, prop: &Prop) -> f32 {
        other_gap(skeleton, pose, &prop.hold.unwrap(), prop, prop.size / 2.0)
    }

    fn cases() -> [(Shape, Vec3); 5] {
        [
            (Shape::Cylinder, Vec3::new(0.03, 1.0, 0.03)),
            (Shape::Box, Vec3::new(0.05, 0.9, 0.012)),
            (Shape::Sphere, Vec3::splat(0.25)),
            (Shape::Box, Vec3::splat(0.4)),
            (Shape::Box, Vec3::new(0.5, 0.3, 0.3)),
        ]
    }

    #[test]
    fn both_hands_reach_sticks_balls_and_boxes_from_the_neutral_pose() {
        for (shape, size) in cases() {
            for hand in [Bone::HandLeft, Bone::HandRight] {
                let (skeleton, pose, prop) = paired(shape, size, hand);
                let gap = gap_of(&skeleton, &pose, &prop);
                assert!(gap < 0.006, "{shape:?} {size} {hand:?}: {gap}");
            }
        }
    }

    #[test]
    fn the_other_hand_follows_when_the_first_one_moves_and_then_rests() {
        for (shape, size) in cases() {
            let (skeleton, mut pose, mut prop) = paired(shape, size, Bone::HandRight);
            let hold = prop.hold.unwrap();
            let start = prop.position;
            for _ in 0..8 {
                let limb = arm(Bone::HandRight);
                let hand = skeleton.world_transforms(&pose)[limb.end.index()];
                let target = Vec3::from(hand.translation) + Vec3::new(0.01, 0.02, 0.005);
                Reach::new(&skeleton, &pose, limb).move_to(&mut pose, target);
                hold.carry(&skeleton.world_transforms(&pose), &mut prop);
                join(&skeleton, &mut pose, &hold, &mut prop, size / 2.0);
            }
            assert!(prop.position.distance(start) > 0.05, "{shape:?} {size}");
            assert!(gap_of(&skeleton, &pose, &prop) < 0.006, "{shape:?} {size}");
            let rest = pose.clone();
            join(&skeleton, &mut pose, &hold, &mut prop, size / 2.0);
            for bone in Bone::ALL {
                let turn = pose.rotation(bone).angle_between(rest.rotation(bone));
                assert!(turn < 5e-3, "{shape:?} {size} {bone:?}: {turn}");
            }
        }
    }

    #[test]
    fn the_first_hand_gives_way_when_the_other_cannot_reach() {
        let size = Vec3::new(0.03, 1.0, 0.03);
        let (skeleton, mut pose, mut prop) = paired(Shape::Cylinder, size, Bone::HandRight);
        let hold = prop.hold.unwrap();
        pose.set_limited(Bone::UpperArmRight, Quat::from_rotation_z(-1.5));
        pose.set_limited(Bone::ForearmRight, Quat::IDENTITY);
        hold.carry(&skeleton.world_transforms(&pose), &mut prop);
        assert!(gap_of(&skeleton, &pose, &prop) > 0.2);
        for _ in 0..4 {
            join(&skeleton, &mut pose, &hold, &mut prop, size / 2.0);
        }
        let gap = gap_of(&skeleton, &pose, &prop);
        assert!(gap < 0.01, "{gap}");
    }

    #[test]
    fn sliding_stays_on_the_stick_and_never_covers_the_first_hand() {
        let size = Vec3::new(0.03, 1.0, 0.03);
        let (skeleton, pose, prop) = paired(Shape::Cylinder, size, Bone::HandRight);
        let world = skeleton.world_transforms(&pose);
        let hold = prop.hold.unwrap();
        let main = main_point(&hold, &world, &skeleton, &prop, size / 2.0).y;
        for along in [-2.0, -0.3, main - 0.01, main, main + 0.01, 0.3, 2.0] {
            let slid = slid(&hold, &world, &skeleton, &prop, size / 2.0, along);
            let point = slid.other.unwrap().point.y;
            assert!(point.abs() <= 0.5, "{point}");
            assert!((point - main).abs() > 0.08, "{point} {main}");
        }
    }

    #[test]
    fn mirroring_a_pair_keeps_both_hands_in_place() {
        for (shape, size) in cases() {
            let (skeleton, pose, mut prop) = paired(shape, size, Bone::HandLeft);
            let pose = pose.mirrored();
            let hold = prop.hold.unwrap().swapped();
            hold.carry(&skeleton.world_transforms(&pose), &mut prop);
            prop.hold = Some(hold);
            assert!(gap_of(&skeleton, &pose, &prop) < 0.007, "{shape:?} {size}");
        }
    }
}
