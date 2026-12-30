use std::f32::consts::TAU;

use glam::{Affine3A, Quat, Vec3};

use crate::core::gesture::face;
use crate::core::ground::Ground;
use crate::core::hold::Hold;
use crate::core::ik::{Limb, Reach};
use crate::core::pair::{CLOSE, HIGH, LOW, bring_to_the_chest, join, other_gap, place_other};
use crate::core::pose::Pose;
use crate::core::prop::Prop;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

pub const TOUCHING: f32 = 0.002;
const GOOD: f32 = 0.002;
const CLEARANCE: f32 = 0.0005;
const PUSHES: usize = 24;
const ROUNDS: usize = 4;
const STUCK_AFTER: usize = 6;
const AROUND: usize = 16;
const FIRST_TURN: f32 = 0.2;
const LAST_TURN: f32 = 0.002;
const SOLID: [Bone; 13] = [
    Bone::Pelvis,
    Bone::Waist,
    Bone::Chest,
    Bone::Neck,
    Bone::Head,
    Bone::ThighLeft,
    Bone::ShinLeft,
    Bone::FootLeft,
    Bone::ToesLeft,
    Bone::ThighRight,
    Bone::ShinRight,
    Bone::FootRight,
    Bone::ToesRight,
];

#[derive(Clone, Copy, Debug)]
pub struct Barriers {
    pub floor: bool,
    pub body: bool,
}

pub struct Holder<'a> {
    pub skeleton: &'a Skeleton,
    pub outline: &'a Ground,
}

pub struct Held<'a> {
    pub hold: &'a Hold,
    pub pieces: &'a [Vec<Vec3>],
    pub half: Vec3,
}

pub struct Earlier<'a> {
    pub pose: &'a Pose,
    pub place: Affine3A,
}

#[derive(Clone, Copy, Debug)]
struct Contact {
    way_out: Vec3,
    depth: f32,
}

pub fn extremes(points: &[Vec3], directions: usize) -> Vec<Vec3> {
    let mut touched: Vec<usize> = (0..directions)
        .filter_map(|step| {
            let y = 1.0 - (2 * step + 1) as f32 / directions as f32;
            let (sin, cos) = (step as f32 * 2.399_963).sin_cos();
            let flat = (1.0 - y * y).sqrt();
            let direction = Vec3::new(cos * flat, y, sin * flat);
            let reach = |index: &usize| points[*index].dot(direction);
            (0..points.len()).max_by(|a, b| reach(a).total_cmp(&reach(b)))
        })
        .collect();
    touched.sort_unstable();
    touched.dedup();
    touched.into_iter().map(|index| points[index]).collect()
}

pub fn depth(holder: &Holder, pose: &Pose, held: &Held, prop: &Prop, barriers: Barriers) -> f32 {
    let world = holder.skeleton.world_transforms(pose);
    deepest(holder, &world, held, prop, barriers, None).map_or(0.0, |contact| contact.depth)
}

pub fn keep_out(
    holder: &Holder,
    pose: &mut Pose,
    held: &Held,
    prop: &mut Prop,
    barriers: Barriers,
    earlier: Option<&Earlier>,
) -> bool {
    for _ in 0..ROUNDS {
        if !push_out(holder, pose, held, prop, barriers, earlier) {
            return false;
        }
        if held.hold.other.is_none() {
            return true;
        }
        join(holder.skeleton, pose, held.hold, prop, held.half);
        if depth(holder, pose, held, prop, barriers) <= TOUCHING {
            return true;
        }
    }
    let is_clear = push_out(holder, pose, held, prop, barriers, earlier);
    place_other(holder.skeleton, pose, held.hold, prop, held.half);
    is_clear
}

pub fn find_room(
    holder: &Holder,
    pose: &mut Pose,
    held: &Held,
    prop: &mut Prop,
    barriers: Barriers,
) {
    let start = (pose.clone(), prop.clone());
    let mut best: Option<(f32, Pose, Prop)> = None;
    for drop in [None, Some(LOW), Some(HIGH)] {
        let (mut pose, mut prop) = start.clone();
        if let Some(drop) = drop {
            bring_to_the_chest(
                holder.skeleton,
                &mut pose,
                held.hold,
                &mut prop,
                held.half,
                drop,
            );
        }
        join(holder.skeleton, &mut pose, held.hold, &mut prop, held.half);
        keep_out(holder, &mut pose, held, &mut prop, barriers, None);
        let deep = depth(holder, &pose, held, &prop, barriers);
        let gap = other_gap(holder.skeleton, &pose, held.hold, &prop, held.half);
        let cost = (deep - TOUCHING).max(0.0) + (gap - CLOSE).max(0.0);
        if best.as_ref().is_none_or(|best| cost < best.0) {
            best = Some((cost, pose, prop));
        }
        if cost < GOOD {
            break;
        }
    }
    if let Some((_, better, moved)) = best {
        (*pose, *prop) = (better, moved);
    }
}

fn push_out(
    holder: &Holder,
    pose: &mut Pose,
    held: &Held,
    prop: &mut Prop,
    barriers: Barriers,
    earlier: Option<&Earlier>,
) -> bool {
    let arm = Limb::ARMS[usize::from(held.hold.hand.is_right())];
    let mut least = f32::MAX;
    let mut stuck = 0;
    for _ in 0..PUSHES {
        let world = holder.skeleton.world_transforms(pose);
        let Some(contact) = deepest(holder, &world, held, prop, barriers, earlier) else {
            return true;
        };
        if contact.depth < least - CLEARANCE {
            least = contact.depth;
            stuck = 0;
        } else {
            stuck += 1;
            if stuck > STUCK_AFTER {
                return false;
            }
        }
        let hand = world[arm.end.index()];
        let push = contact.way_out * (contact.depth + CLEARANCE);
        let wrist = Vec3::from(hand.translation) + push;
        Reach::new(holder.skeleton, pose, arm).move_to(pose, wrist);
        face(holder.skeleton, pose, arm.end, rotation_of(&hand));
        held.hold
            .carry(&holder.skeleton.world_transforms(pose), prop);
    }
    depth(holder, pose, held, prop, barriers) <= TOUCHING
}

fn deepest(
    holder: &Holder,
    world: &[Affine3A; Bone::COUNT],
    held: &Held,
    prop: &Prop,
    barriers: Barriers,
    earlier: Option<&Earlier>,
) -> Option<Contact> {
    let place = prop.place();
    let mut worst: Option<Contact> = None;
    let mut consider = |contact: Contact| {
        let least = worst.map_or(TOUCHING, |worst| worst.depth);
        if contact.depth > least {
            worst = Some(contact);
        }
    };
    if barriers.floor {
        let points = held.pieces.iter().flatten();
        let lowest = points
            .map(|point| place.transform_point3(*point).y)
            .fold(f32::MAX, f32::min);
        consider(Contact {
            way_out: Vec3::Y,
            depth: -lowest,
        });
    }
    if !barriers.body {
        return worst;
    }
    let before = earlier.map(|earlier| {
        let world = holder.skeleton.world_transforms(earlier.pose);
        (world, earlier.place)
    });
    for bone in SOLID {
        let part = seen_from(holder, world, bone, &place);
        let (center, radius) = around(&part);
        for piece in held.pieces {
            let (middle, reach) = around(piece);
            if center.distance(middle) > radius + reach {
                continue;
            }
            let Some(mut contact) = overlap(piece, &part) else {
                continue;
            };
            if contact.depth <= TOUCHING {
                continue;
            }
            if let Some((world, place)) = &before {
                let old = seen_from(holder, world, bone, place);
                let side = descend(piece, &old, start(piece, &old), false);
                contact = descend(piece, &part, side, true);
            }
            contact.way_out = place.transform_vector3(contact.way_out);
            consider(contact);
        }
    }
    worst
}

fn seen_from(
    holder: &Holder,
    world: &[Affine3A; Bone::COUNT],
    bone: Bone,
    place: &Affine3A,
) -> Vec<Vec3> {
    let local = place.inverse() * world[bone.index()];
    let points = holder.outline.points(bone).iter();
    points.map(|point| local.transform_point3(*point)).collect()
}

fn around(points: &[Vec3]) -> (Vec3, f32) {
    let center = points.iter().sum::<Vec3>() / points.len().max(1) as f32;
    let distances = points.iter().map(|point| point.distance(center));
    (center, distances.fold(0.0, f32::max))
}

fn along(piece: &[Vec3], part: &[Vec3], way_out: Vec3) -> Contact {
    let farthest = part.iter().map(|point| point.dot(way_out));
    let nearest = piece.iter().map(|point| point.dot(way_out));
    Contact {
        way_out,
        depth: farthest.fold(f32::MIN, f32::max) - nearest.fold(f32::MAX, f32::min),
    }
}

fn overlap(piece: &[Vec3], part: &[Vec3]) -> Option<Contact> {
    let first = start(piece, part);
    if first.depth <= 0.0 {
        return None;
    }
    let contact = descend(piece, part, first, true);
    (contact.depth > 0.0).then_some(contact)
}

fn start(piece: &[Vec3], part: &[Vec3]) -> Contact {
    let mut best = along(piece, part, Vec3::Y);
    for axis in 0..3 {
        let [across, up] = [1, 2].map(|step| Vec3::AXES[(axis + step) % 3]);
        for step in 0..AROUND {
            let (sin, cos) = (TAU * step as f32 / AROUND as f32).sin_cos();
            let contact = along(piece, part, across * cos + up * sin);
            if contact.depth < best.depth {
                best = contact;
            }
        }
    }
    best
}

fn descend(piece: &[Vec3], part: &[Vec3], from: Contact, until_free: bool) -> Contact {
    let mut best = along(piece, part, from.way_out);
    let mut turn = FIRST_TURN;
    while turn > LAST_TURN {
        if until_free && best.depth <= 0.0 {
            break;
        }
        let way_out = best.way_out;
        let mut improved = false;
        for axis in Vec3::AXES {
            for angle in [-turn, turn] {
                let turned = (Quat::from_axis_angle(axis, angle) * way_out).normalize();
                let contact = along(piece, part, turned);
                if contact.depth < best.depth - 1e-6 {
                    best = contact;
                    improved = true;
                }
            }
        }
        if !improved {
            turn /= 2.0;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::prop::Shape;
    use crate::mannequin::Body;
    use crate::shapes::Model;

    const BOTH: Barriers = Barriers {
        floor: true,
        body: true,
    };

    struct Scene {
        body: Body,
        model: Model,
        pose: Pose,
        prop: Prop,
    }

    impl Scene {
        fn new(shape: Shape, size: Vec3) -> Self {
            let body = Body::new(&Default::default());
            let mut prop = Prop::new(shape);
            prop.size = size;
            let model = Model::new(&prop);
            let pose = Pose::neutral(&body.skeleton);
            let hold = Hold::fitting(0, Bone::HandLeft, &body.skeleton, model.half);
            hold.carry(&body.skeleton.world_transforms(&pose), &mut prop);
            prop.hold = Some(hold);
            Self {
                body,
                model,
                pose,
                prop,
            }
        }

        fn place(&mut self, position: Vec3, rotation: Quat) {
            self.prop.position = position;
            self.prop.rotation = rotation;
            let world = self.body.skeleton.world_transforms(&self.pose);
            self.prop.hold = Some(Hold::keeping(0, Bone::HandLeft, &world, &self.prop));
        }

        fn run<T>(&mut self, act: impl FnOnce(&Holder, &mut Pose, &Held, &mut Prop) -> T) -> T {
            let holder = Holder {
                skeleton: &self.body.skeleton,
                outline: &self.body.ground,
            };
            let hold = self.prop.hold.unwrap();
            let held = Held {
                hold: &hold,
                pieces: &self.model.pieces,
                half: self.model.half,
            };
            act(&holder, &mut self.pose, &held, &mut self.prop)
        }

        fn depth(&mut self, barriers: Barriers) -> f32 {
            self.run(|holder, pose, held, prop| depth(holder, pose, held, prop, barriers))
        }

        fn thigh(&self) -> Vec3 {
            let world = self.body.skeleton.world_transforms(&self.pose);
            let [hip, knee] = [Bone::ThighLeft, Bone::ShinLeft]
                .map(|bone| Vec3::from(world[bone.index()].translation));
            hip.midpoint(knee)
        }
    }

    #[test]
    fn a_stick_inside_the_leg_leaves_by_the_side_it_came_from() {
        let across = Quat::from_rotation_x(TAU / 4.0);
        for (side, came) in [(1.0, 0.2), (-1.0, -0.13)] {
            let mut scene = Scene::new(Shape::Cylinder, Vec3::new(0.03, 0.6, 0.03));
            let thigh = scene.thigh();
            scene.place(thigh + Vec3::X * came, across);
            let place = scene.prop.place();
            let earlier = scene.pose.clone();
            scene.place(thigh - Vec3::X * side * 0.01, across);
            assert!(scene.depth(BOTH) > 0.05);
            scene.run(|holder, pose, held, prop| {
                let earlier = Earlier {
                    pose: &earlier,
                    place,
                };
                keep_out(holder, pose, held, prop, BOTH, Some(&earlier));
            });
            let moved = (scene.prop.position - thigh).x * side;
            assert!(moved > 0.04, "{side}: {moved}");
        }
    }

    #[test]
    fn a_stick_below_the_floor_lifts_the_hand_only_when_the_floor_is_solid() {
        let mut scene = Scene::new(Shape::Cylinder, Vec3::new(0.03, 1.6, 0.03));
        let low = (scene.prop.position + Vec3::X * 0.15).with_y(0.75);
        scene.place(low, Quat::IDENTITY);
        let only_body = Barriers {
            floor: false,
            body: true,
        };
        assert!(scene.depth(only_body) <= TOUCHING);
        let start = scene.depth(BOTH);
        assert!(start > 0.03, "{start}");
        let clear =
            scene.run(|holder, pose, held, prop| keep_out(holder, pose, held, prop, BOTH, None));
        assert!(clear);
        assert!(scene.depth(BOTH) <= TOUCHING);
        assert!(scene.prop.position.y > low.y + 0.04);
    }

    #[test]
    fn a_ring_can_go_around_the_waist_but_not_through_it() {
        let mut scene = Scene::new(Shape::Ring, Vec3::new(0.9, 0.04, 0.9));
        let world = scene.body.skeleton.world_transforms(&scene.pose);
        let waist = Vec3::from(world[Bone::Waist.index()].translation);
        scene.place(waist, Quat::IDENTITY);
        assert!(scene.depth(BOTH) <= TOUCHING);
        scene.place(waist + Vec3::Z * 0.4, Quat::IDENTITY);
        assert!(scene.depth(BOTH) > 0.02);
    }

    #[test]
    fn every_solid_part_has_an_outline() {
        let body = Body::new(&Default::default());
        for bone in SOLID {
            assert!(body.ground.points(bone).len() > 20, "{bone:?}");
        }
    }
}
