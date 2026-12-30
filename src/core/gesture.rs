use std::f32::consts::PI;

use glam::{Affine3A, Quat, Vec3};

use crate::core::drag::{ScreenPlane, Spin};
use crate::core::ground::{Ground, TOUCHING};
use crate::core::hand::curl;
use crate::core::ik::{FASTEST_TURN, Limb, Reach, minimize};
use crate::core::limits::{Limit, hinge_angles, hinge_rotation};
use crate::core::picking::Ray;
use crate::core::pose::Pose;
use crate::core::skeleton::{Bone, Skeleton, rotation_of};

const SOFT_ZONE: f32 = 0.02;
const STEADINESS: f32 = 0.02;
const RING_OVERSHOOT: f32 = 0.3;
const STILL: f32 = 1e-3;
const OUT_OF_REACH: f32 = 0.01;
const CURL_REACH: f32 = 2.2;
const CURL_ARM: f32 = 0.05;
const REACH_STEPS: usize = 4;
const FOOT_DRIFT: f32 = 0.01;
const RAISE_STEPS: usize = 11;
const FARTHEST_SLIDE: f32 = 10.0;

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub bone: Bone,
    pub point: Vec3,
}

#[derive(Debug)]
pub struct Gesture {
    kind: Kind,
    pinned: Vec<Planted>,
    start: Pose,
}

#[derive(Debug)]
enum Kind {
    Reach {
        limb: Limb,
        grabbed: Vec3,
        plane: ScreenPlane,
        level: Option<Quat>,
        slack: Slack,
    },
    Turn {
        bone: Bone,
        grabbed: Vec3,
    },
    Curl {
        digit: [Bone; 3],
        joint: usize,
        start: [Quat; 3],
        grabbed: Vec3,
        angle: f32,
    },
    Ring(RingTurn),
    Body {
        from_hand: Vec3,
        plane: ScreenPlane,
    },
    Swivel {
        limb: Limb,
        gap: f32,
        end_rotation: Quat,
    },
    Slide {
        from_hand: Vec3,
    },
}

#[derive(Clone, Copy, Debug)]
struct Slack {
    raw: f32,
    lost: f32,
}

#[derive(Debug)]
struct RingTurn {
    bone: Bone,
    start: Quat,
    spin: Spin,
}

#[derive(Debug)]
struct Planted {
    limb: Limb,
    position: Vec3,
    rotation: Quat,
}

impl Gesture {
    pub fn drag_part(
        skeleton: &Skeleton,
        pose: &Pose,
        hit: Hit,
        view: Vec3,
        pin_feet: bool,
    ) -> Self {
        let world = skeleton.world_transforms(pose);
        let bone = &world[hit.bone.index()];
        let grabbed = bone.inverse().transform_point3(hit.point);
        let mut plane = ScreenPlane {
            point: hit.point,
            view,
            offset: Vec3::ZERO,
        };
        let limb = Limb::containing(hit.bone).filter(|limb| limb.end == hit.bone);
        let kind = match (hit.bone, limb) {
            (Bone::Root | Bone::Pelvis, _) => Kind::Body {
                from_hand: pose.root_position - hit.point,
                plane,
            },
            (_, Some(limb)) => {
                let reach = Reach::new(skeleton, pose, limb);
                let raw = harden(reach.distance, reach.longest());
                plane.offset = reach.direction * (raw - reach.distance);
                Kind::Reach {
                    limb,
                    grabbed,
                    plane,
                    level: limb.is_leg().then(|| rotation_of(bone)),
                    slack: Slack {
                        raw,
                        lost: reach.distance - soften(raw, reach.longest()),
                    },
                }
            }
            (bone, None) => match bone.digit() {
                Some((_, joint @ (1 | 2))) => {
                    let base = bone.index() - joint;
                    let digit = [0, 1, 2].map(|joint| Bone::ALL[base + joint]);
                    Kind::Curl {
                        digit,
                        joint,
                        start: digit.map(|bone| pose.rotation(bone)),
                        grabbed,
                        angle: 0.0,
                    }
                }
                _ => Kind::Turn { bone, grabbed },
            },
        };
        let moves_body = matches!(kind, Kind::Body { .. });
        Self {
            kind,
            pinned: planted_feet(&world, pin_feet && moves_body),
            start: pose.clone(),
        }
    }

    pub fn drag_hand_by(
        skeleton: &Skeleton,
        pose: &Pose,
        hand: Bone,
        grabbed: Vec3,
        view: Vec3,
    ) -> Self {
        let joint = skeleton.world_transforms(pose)[hand.index()].translation;
        let hit = Hit {
            bone: hand,
            point: joint.into(),
        };
        let mut gesture = Self::drag_part(skeleton, pose, hit, view, false);
        if let Kind::Reach { plane, .. } = &mut gesture.kind {
            plane.offset += plane.point - grabbed;
            plane.point = grabbed;
        }
        gesture
    }

    pub fn turn_ring(
        skeleton: &Skeleton,
        pose: &Pose,
        bone: Bone,
        axis: Vec3,
        grabbed: Vec3,
        view: Vec3,
        pin_feet: bool,
    ) -> Self {
        let world = skeleton.world_transforms(pose);
        let center = Vec3::from(world[bone.index()].translation);
        Self {
            kind: Kind::Ring(RingTurn {
                bone,
                start: rotation_of(&world[bone.index()]),
                spin: Spin::new(axis, center, grabbed, view),
            }),
            pinned: planted_feet(&world, pin_feet && bone == Bone::Pelvis),
            start: pose.clone(),
        }
    }

    pub fn swivel(skeleton: &Skeleton, pose: &Pose, limb: Limb, gap: f32) -> Self {
        let world = skeleton.world_transforms(pose);
        Self {
            kind: Kind::Swivel {
                limb,
                gap,
                end_rotation: rotation_of(&world[limb.end.index()]),
            },
            pinned: Vec::new(),
            start: pose.clone(),
        }
    }

    pub fn slide(pose: &Pose, grabbed: Vec3) -> Self {
        Self {
            kind: Kind::Slide {
                from_hand: pose.root_position - grabbed,
            },
            pinned: Vec::new(),
            start: pose.clone(),
        }
    }

    pub fn ring_bone(&self) -> Option<Bone> {
        match &self.kind {
            Kind::Ring(ring) => Some(ring.bone),
            _ => None,
        }
    }

    pub fn push(&mut self, distance: f32) {
        if let Kind::Reach { plane, .. } | Kind::Body { plane, .. } = &mut self.kind {
            plane.offset += plane.view * distance;
        }
    }

    pub fn update(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut Pose,
        ray: &Ray,
        ground: Option<&Ground>,
    ) -> bool {
        let before = pose.clone();
        let held = self.held();
        if ground.is_some() {
            self.release(pose, held);
            if !matches!(self.kind, Kind::Body { .. }) {
                pose.root_position = self.start.root_position;
            }
        }
        match &mut self.kind {
            Kind::Reach {
                limb,
                grabbed,
                plane,
                level,
                slack,
            } => {
                if let Some(mut target) = plane.target(ray) {
                    for _ in 0..REACH_STEPS {
                        reach_for(skeleton, pose, *limb, *grabbed, target, *level, *slack);
                        let end = limb.end.branch();
                        let depth = ground.map_or(0.0, |g| g.depth(skeleton, pose, &end));
                        if depth <= TOUCHING {
                            break;
                        }
                        target.y += depth;
                    }
                }
            }
            Kind::Turn { bone, grabbed } => turn(skeleton, pose, *bone, *grabbed, ray),
            Kind::Curl {
                digit,
                joint,
                start,
                grabbed,
                angle,
            } => {
                let shares = match digit[0].digit() {
                    Some((0, _)) => [0.0, 0.9, 1.0],
                    _ => [0.9, 1.0, 0.6],
                };
                let bend = |pose: &mut Pose, angle: f32| {
                    for ((bone, start), share) in digit.iter().zip(*start).zip(shares) {
                        if share > 0.0 {
                            pose.set_limited(*bone, start * curl(*bone, angle * share));
                        }
                    }
                };
                *angle = minimize([-CURL_REACH, CURL_REACH], *angle, |candidate| {
                    let mut bent = pose.clone();
                    bend(&mut bent, candidate);
                    let world = skeleton.world_transforms(&bent);
                    let point = world[digit[*joint].index()].transform_point3(*grabbed);
                    ray.distance(point) + STEADINESS * CURL_ARM * (candidate - *angle).abs()
                });
                bend(pose, *angle);
            }
            Kind::Ring(ring) => ring.update(skeleton, pose, ray),
            Kind::Body { from_hand, plane } => {
                if let Some(target) = plane.target(ray) {
                    pose.root_position = target + *from_hand;
                }
            }
            Kind::Swivel {
                limb,
                gap,
                end_rotation,
            } => {
                let reach = Reach::new(skeleton, pose, *limb);
                let radius = reach.elbow_handle(0.0, *gap).distance(reach.shoulder);
                let angle = minimize([-PI, PI], 0.0, |angle| {
                    ray.distance(reach.elbow_handle(angle, *gap))
                        + STEADINESS * radius * angle.abs()
                });
                reach.swivel_to(pose, angle);
                face(skeleton, pose, limb.end, *end_rotation);
            }
            Kind::Slide { from_hand } => {
                if let Some(point) = ray.hit_plane(Vec3::ZERO, Vec3::Y) {
                    let place = (point + *from_hand)
                        .with_y(0.0)
                        .clamp_length_max(FARTHEST_SLIDE);
                    pose.root_position.x = place.x;
                    pose.root_position.z = place.z;
                }
            }
        }
        self.pin(skeleton, pose);
        if let Some(ground) = ground {
            self.keep_above(ground, skeleton, pose, &before, held);
        }
        let still = settle(&before, pose);
        if let Some(ground) = ground {
            ground.raise(skeleton, pose);
        }
        still
    }

    fn pin(&self, skeleton: &Skeleton, pose: &mut Pose) {
        for foot in &self.pinned {
            Reach::new(skeleton, pose, foot.limb).move_to(pose, foot.position);
            face(skeleton, pose, foot.limb.end, foot.rotation);
        }
    }

    fn moved_bone(&self) -> Bone {
        match &self.kind {
            Kind::Reach { limb, .. } | Kind::Swivel { limb, .. } => limb.end,
            Kind::Turn { bone, .. } => *bone,
            Kind::Curl { digit, .. } => digit[0],
            Kind::Ring(ring) => ring.bone,
            Kind::Body { .. } | Kind::Slide { .. } => Bone::Pelvis,
        }
    }

    fn held(&self) -> Option<Limb> {
        Limb::containing(self.moved_bone().holder())
    }

    fn release(&self, pose: &mut Pose, held: Option<Limb>) {
        let moved = self.moved_bone();
        for toes in [Bone::ToesLeft, Bone::ToesRight] {
            if toes != moved {
                pose.set_rotation(toes, self.start.rotation(toes));
            }
        }
        for limb in Limb::all().filter(|limb| Some(*limb) != held) {
            if self.pinned.iter().any(|foot| foot.limb == limb) {
                continue;
            }
            for bone in [limb.upper, limb.lower, limb.end] {
                pose.set_rotation(bone, self.start.rotation(bone));
            }
        }
    }

    fn keep_above(
        &self,
        ground: &Ground,
        skeleton: &Skeleton,
        pose: &mut Pose,
        before: &Pose,
        held: Option<Limb>,
    ) {
        let reaching = matches!(self.kind, Kind::Reach { .. });
        if let Some(arm) = held.filter(|limb| !limb.is_leg() && !reaching) {
            stop_at(ground, skeleton, pose, before, arm);
        }
        let base = pose.clone();
        let supported = |lift: f32| {
            let mut pose = base.clone();
            pose.root_position.y += lift;
            self.pin(skeleton, &mut pose);
            let carried = skeleton.world_transforms(&pose);
            for limb in Limb::all() {
                let pinned = self.pinned.iter().any(|foot| foot.limb == limb);
                if Some(limb) != held && !pinned {
                    ground.plant(skeleton, &mut pose, limb);
                } else if limb.end.branch().last() != Some(&self.moved_bone()) {
                    ground.bend_toes(skeleton, &mut pose, limb);
                }
            }
            let depth = ground.depth(skeleton, &pose, &Bone::ALL);
            let world = skeleton.world_transforms(&pose);
            let in_place = Limb::LEGS.into_iter().all(|leg| {
                let [from, to] = [&carried, &world].map(|w| w[leg.end.index()].translation);
                (to - from).with_y(0.0).length() < FOOT_DRIFT
            });
            (pose, in_place && depth <= TOUCHING)
        };
        let (planted, clear) = supported(0.0);
        *pose = planted;
        if clear {
            return;
        }
        let (mut low, mut high) = (0.0, ground.depth(skeleton, &base, &Bone::ALL).max(0.0));
        *pose = supported(high).0;
        for _ in 0..RAISE_STEPS {
            let middle = f32::midpoint(low, high);
            let (planted, clear) = supported(middle);
            if clear {
                high = middle;
                *pose = planted;
            } else {
                low = middle;
            }
        }
    }
}

fn stop_at(ground: &Ground, skeleton: &Skeleton, pose: &mut Pose, before: &Pose, arm: Limb) {
    let bones = arm.upper.branch();
    let allowed = ground.depth(skeleton, before, &bones).max(TOUCHING);
    if ground.depth(skeleton, pose, &bones) <= allowed {
        return;
    }
    let wanted = pose.clone();
    let part_way = |share: f32| {
        let mut pose = wanted.clone();
        for bone in &bones {
            let turn = before.rotation(*bone).slerp(wanted.rotation(*bone), share);
            pose.set_rotation(*bone, turn);
        }
        pose
    };
    let (mut free, mut blocked) = (0.0, 1.0);
    for _ in 0..10 {
        let middle = f32::midpoint(free, blocked);
        if ground.depth(skeleton, &part_way(middle), &bones) <= allowed {
            free = middle;
        } else {
            blocked = middle;
        }
    }
    *pose = part_way(free);
}

fn settle(before: &Pose, pose: &mut Pose) -> bool {
    let mut still = before.root_position.distance(pose.root_position) < STILL;
    for bone in Bone::ALL {
        let (from, to) = (before.rotation(bone), pose.rotation(bone));
        let turn = from.angle_between(to);
        if turn > FASTEST_TURN {
            pose.set_limited(bone, from.slerp(to, FASTEST_TURN / turn));
        }
        still &= turn < STILL;
    }
    still
}

impl Slack {
    fn apply(&self, raw: f32, longest: f32) -> f32 {
        let moved = (raw - self.raw).abs() / (SOFT_ZONE * longest);
        soften(raw, longest) + self.lost * (1.0 - moved).max(0.0)
    }
}

impl RingTurn {
    fn update(&mut self, skeleton: &Skeleton, pose: &mut Pose, ray: &Ray) {
        if !self.spin.follow(ray) {
            return;
        }
        let wanted = self.spin.rotation() * self.start;
        face(skeleton, pose, self.bone, wanted);

        if !matches!(Limit::of(self.bone), Limit::Free) && self.spin.goes_around() {
            let world = skeleton.world_transforms(pose);
            let turned = rotation_of(&world[self.bone.index()]) * self.start.inverse();
            let reached = 2.0 * turned.xyz().dot(self.spin.axis).atan2(turned.w);
            let reached = (reached + PI).rem_euclid(2.0 * PI) - PI;
            self.spin.angle = self
                .spin
                .angle
                .clamp(reached - RING_OVERSHOOT, reached + RING_OVERSHOOT);
        }
    }
}

pub fn turn_axes(skeleton: &Skeleton, pose: &Pose, bone: Bone) -> [Option<Vec3>; 3] {
    let world = skeleton.world_transforms(pose);
    Limit::of(bone).axes(
        parent_rotation(&world, bone),
        rotation_of(&world[bone.index()]),
    )
}

fn parent_rotation(world: &[Affine3A; Bone::COUNT], bone: Bone) -> Quat {
    bone.parent()
        .map_or(Quat::IDENTITY, |parent| rotation_of(&world[parent.index()]))
}

pub fn face(skeleton: &Skeleton, pose: &mut Pose, bone: Bone, world_rotation: Quat) {
    let parent = parent_rotation(&skeleton.world_transforms(pose), bone);
    pose.set_limited(bone, parent.inverse() * world_rotation);
}

fn planted_feet(world: &[Affine3A; Bone::COUNT], enabled: bool) -> Vec<Planted> {
    if !enabled {
        return Vec::new();
    }
    Limb::LEGS
        .into_iter()
        .map(|limb| {
            let foot = &world[limb.end.index()];
            Planted {
                limb,
                position: foot.translation.into(),
                rotation: rotation_of(foot),
            }
        })
        .collect()
}

fn reach_for(
    skeleton: &Skeleton,
    pose: &mut Pose,
    limb: Limb,
    grabbed: Vec3,
    target: Vec3,
    level: Option<Quat>,
    slack: Slack,
) {
    let mut joint_to_hand: Option<Vec3> = None;
    for _ in 0..6 {
        let end = skeleton.world_transforms(pose)[limb.end.index()];
        let now = level.map_or_else(|| end.transform_vector3(grabbed), |level| level * grabbed);
        let blended = joint_to_hand.map_or(now, |last| last.midpoint(now));
        joint_to_hand = Some(blended);
        let reach = Reach::new(skeleton, pose, limb);
        let wanted = target - blended - reach.shoulder;
        let distance = slack.apply(wanted.length(), reach.longest());
        let goal = reach.shoulder + wanted.normalize_or(reach.direction) * distance;
        reach.move_to(pose, goal);
        if let Some(level) = level {
            face(skeleton, pose, limb.end, level);
        }
        let arrived = skeleton.world_transforms(pose)[limb.end.index()].translation;
        let settled = arrived.distance(end.translation) < 1e-4;
        if settled || goal.distance(arrived.into()) > OUT_OF_REACH {
            break;
        }
    }
}

fn turn(skeleton: &Skeleton, pose: &mut Pose, bone: Bone, grabbed: Vec3, ray: &Ray) {
    let world = skeleton.world_transforms(pose);
    let current = world[bone.index()];
    let joint = Vec3::from(current.translation);
    let parent = parent_rotation(&world, bone);
    let radius = grabbed.length();

    if let Limit::Hinge { flex, .. } = Limit::of(bone) {
        let (angle, twist) = hinge_angles(pose.rotation(bone), flex);
        let best = minimize(flex, angle, |candidate| {
            let point = joint + parent * hinge_rotation(candidate, twist) * grabbed;
            ray.distance(point) + STEADINESS * radius * (candidate - angle).abs()
        });
        pose.set_limited(bone, hinge_rotation(best, twist));
        return;
    }

    let arm = current.transform_vector3(grabbed).normalize_or(Vec3::Y);
    let candidates = ray.hit_sphere(joint, radius).unwrap_or_else(|| {
        let edge = ray.closest_point(joint) - joint;
        [joint + edge.normalize_or(arm) * radius; 2]
    });
    let [near, far] = candidates.map(|point| (point - joint).normalize_or(arm));
    let wanted = if near.dot(arm) >= far.dot(arm) {
        near
    } else {
        far
    };
    let rotation = Quat::from_rotation_arc(arm, wanted) * rotation_of(&current);
    pose.set_limited(bone, parent.inverse() * rotation);
}

fn soften(distance: f32, longest: f32) -> f32 {
    let zone = SOFT_ZONE * longest;
    let edge = longest - zone;
    if distance <= edge {
        distance
    } else {
        longest - zone * (-(distance - edge) / zone).exp()
    }
}

fn harden(distance: f32, longest: f32) -> f32 {
    let zone = SOFT_ZONE * longest;
    let edge = longest - zone;
    let distance = distance.min(longest - 0.05 * zone);
    if distance <= edge {
        distance
    } else {
        edge - zone * ((longest - distance) / zone).ln()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Skeleton, Pose) {
        let skeleton = Skeleton::default();
        let pose = Pose::neutral(&skeleton);
        (skeleton, pose)
    }

    fn looking(view: Vec3, at: Vec3) -> Ray {
        Ray {
            origin: at - view * 5.0,
            direction: view,
        }
    }

    fn position(skeleton: &Skeleton, pose: &Pose, bone: Bone) -> Vec3 {
        skeleton.world_transforms(pose)[bone.index()]
            .translation
            .into()
    }

    fn grab(skeleton: &Skeleton, pose: &Pose, bone: Bone, local: Vec3) -> Hit {
        Hit {
            bone,
            point: skeleton.world_transforms(pose)[bone.index()].transform_point3(local),
        }
    }

    fn grabbed_point(skeleton: &Skeleton, pose: &Pose, bone: Bone, local: Vec3) -> Vec3 {
        grab(skeleton, pose, bone, local).point
    }

    #[test]
    fn dragged_hand_stays_under_the_cursor() {
        let (skeleton, mut pose) = setup();
        let palm = Vec3::new(0.0, -0.06, 0.0);
        let hit = grab(&skeleton, &pose, Bone::HandLeft, palm);
        let view = Vec3::NEG_Z;
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
        for step in 1..=60 {
            let at = hit.point + Vec3::new(0.10, 0.6, 0.0) * step as f32 / 60.0;
            gesture.update(&skeleton, &mut pose, &looking(view, at), None);
            let palm = grabbed_point(&skeleton, &pose, Bone::HandLeft, palm);
            let miss = (palm - at).reject_from(view).length();
            assert!(miss < 0.03, "passo {step}: {miss}");
        }
    }

    #[test]
    fn dragging_a_fingertip_curls_the_whole_finger_and_back() {
        for tip in [Bone::IndexTipLeft, Bone::LittleTipRight, Bone::ThumbTipLeft] {
            let (skeleton, mut pose) = setup();
            let start = pose.clone();
            let local = Vec3::new(0.0, -0.012, 0.0);
            let hit = grab(&skeleton, &pose, tip, local);
            let middle = Bone::ALL[tip.index() - 1];
            let mut folded = pose.clone();
            let base = Bone::ALL[tip.index() - 2];
            let shares = match tip.digit() {
                Some((0, _)) => [0.0, 0.45, 0.5],
                _ => [0.45, 0.5, 0.3],
            };
            for (bone, angle) in [base, middle, tip].into_iter().zip(shares) {
                folded.set_limited(bone, pose.rotation(bone) * curl(bone, angle));
            }
            let toward = grabbed_point(&skeleton, &folded, tip, local);
            let view = {
                let world = skeleton.world_transforms(&pose);
                let axis = curl(middle, 1.0).to_scaled_axis().normalize();
                (world[middle.index()].transform_vector3(axis)).normalize()
            };
            let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
            for _ in 0..12 {
                gesture.update(&skeleton, &mut pose, &looking(view, toward), None);
            }
            let miss = (grabbed_point(&skeleton, &pose, tip, local) - toward)
                .reject_from(view)
                .length();
            assert!(miss < 0.003, "{tip:?}: {miss}");
            assert!(pose.rotation(middle).angle_between(start.rotation(middle)) > 0.2);
            for _ in 0..12 {
                gesture.update(&skeleton, &mut pose, &looking(view, hit.point), None);
            }
            for bone in [middle, tip] {
                let error = pose.rotation(bone).angle_between(start.rotation(bone));
                assert!(error < 0.03, "{bone:?}: {error}");
            }
        }
    }

    fn floor() -> Ground {
        let parts = crate::mannequin::build(&Default::default());
        crate::mannequin::ground(&parts)
    }

    fn sweep(
        skeleton: &Skeleton,
        pose: &mut Pose,
        gesture: &mut Gesture,
        from: Vec3,
        by: Vec3,
        ground: &Ground,
    ) -> f32 {
        let view = Vec3::NEG_X;
        let mut deepest = f32::MIN;
        for step in 0..=60 {
            let ray = looking(view, from + by * step as f32 / 60.0);
            gesture.update(skeleton, pose, &ray, Some(ground));
            deepest = deepest.max(ground.depth(skeleton, pose, &Bone::ALL));
        }
        for _ in 0..10 {
            gesture.update(skeleton, pose, &looking(view, from + by), Some(ground));
        }
        deepest.max(ground.depth(skeleton, pose, &Bone::ALL))
    }

    #[test]
    fn nothing_passes_through_the_floor_while_dragging() {
        let ground = floor();
        let view = Vec3::NEG_X;
        for (bone, local, by) in [
            (
                Bone::Pelvis,
                Vec3::new(0.1, 0.0, 0.0),
                Vec3::new(0.0, -0.3, 0.0),
            ),
            (
                Bone::Pelvis,
                Vec3::new(0.1, 0.0, 0.0),
                Vec3::new(0.0, -1.2, 0.1),
            ),
            (Bone::FootLeft, Vec3::ZERO, Vec3::new(0.0, -0.3, 0.3)),
            (Bone::HandLeft, Vec3::ZERO, Vec3::new(0.0, -1.0, 0.4)),
            (Bone::ShinLeft, Vec3::NEG_Y * 0.2, Vec3::new(0.0, 0.1, -0.4)),
            (Bone::Waist, Vec3::Y * 0.1, Vec3::new(0.0, -0.2, 0.4)),
        ] {
            let (skeleton, mut pose) = setup();
            let hit = grab(&skeleton, &pose, bone, local);
            let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
            let deepest = sweep(&skeleton, &mut pose, &mut gesture, hit.point, by, &ground);
            assert!(deepest < 0.003, "{bone:?} {by}: {deepest}");
        }
    }

    #[test]
    fn lowering_the_body_bends_the_knees_and_raising_it_straightens_them() {
        let ground = floor();
        let (skeleton, start) = setup();
        let mut pose = start.clone();
        let hit = grab(&skeleton, &pose, Bone::Pelvis, Vec3::new(0.1, 0.0, 0.0));
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, Vec3::NEG_X, false);
        let down = Vec3::new(0.0, -0.22, 0.0);
        sweep(&skeleton, &mut pose, &mut gesture, hit.point, down, &ground);
        let lowered = start.root_position.y - pose.root_position.y;
        assert!((lowered - 0.22).abs() < 0.01, "{lowered}");
        for foot in [Bone::FootLeft, Bone::FootRight] {
            let (now, then) = (
                position(&skeleton, &pose, foot),
                position(&skeleton, &start, foot),
            );
            assert!(now.distance(then) < 0.01, "{foot:?} andou");
        }
        sweep(
            &skeleton,
            &mut pose,
            &mut gesture,
            hit.point + down,
            -down,
            &ground,
        );
        for bone in Bone::ALL {
            let error = pose.rotation(bone).angle_between(start.rotation(bone));
            assert!(error < 0.02, "{bone:?}: {error}");
        }
    }

    #[test]
    fn lifting_the_heel_bends_the_toes_and_raises_the_body() {
        let ground = floor();
        let (skeleton, start) = setup();
        let mut pose = start.clone();
        let foot = Bone::FootLeft;
        let ankle = position(&skeleton, &pose, foot);
        let radius = Vec3::new(0.0, 0.0, 0.2);
        let view = Vec3::NEG_X;
        let mut gesture =
            Gesture::turn_ring(&skeleton, &pose, foot, Vec3::X, ankle + radius, view, false);
        for step in 0..=40 {
            let angle = 0.6 * step as f32 / 40.0;
            let at = ankle + Quat::from_rotation_x(angle) * radius;
            gesture.update(&skeleton, &mut pose, &looking(view, at), Some(&ground));
        }
        assert!(pose.root_position.y > start.root_position.y + 0.04);
        let toes = pose.rotation(Bone::ToesLeft).to_scaled_axis().x;
        assert!((-0.8..-0.4).contains(&toes), "{toes}");
        assert!(ground.depth(&skeleton, &pose, &Bone::ALL).abs() < 0.004);
    }

    #[test]
    fn sliding_moves_the_whole_figure_over_the_floor() {
        let ground = floor();
        let (skeleton, start) = setup();
        for ground in [None, Some(&ground)] {
            let mut pose = start.clone();
            let grabbed = Vec3::new(0.1, 0.0, 0.05);
            let mut gesture = Gesture::slide(&pose, grabbed);
            let view = Vec3::new(-0.3, -0.5, -0.8).normalize();
            let to = Vec3::new(1.2, 0.0, -0.7);
            let ray = looking(view, grabbed + to);
            gesture.update(&skeleton, &mut pose, &ray, ground);
            assert!(gesture.update(&skeleton, &mut pose, &ray, ground));
            let moved = pose.root_position - start.root_position;
            assert!(moved.distance(to) < 1e-3, "{moved}");
            for bone in Bone::ALL {
                let error = pose.rotation(bone).angle_between(start.rotation(bone));
                assert!(error < 1e-3, "{bone:?}");
            }
            let level = looking(Vec3::new(0.0, -0.002, -1.0).normalize(), Vec3::Y * 0.9);
            gesture.update(&skeleton, &mut pose, &level, ground);
            let place = pose.root_position.with_y(0.0);
            assert!(place.length() < FARTHEST_SLIDE + 0.01);
        }
    }

    #[test]
    fn the_floor_never_makes_a_limb_jump() {
        let ground = floor();
        for bone in [Bone::Pelvis, Bone::FootRight, Bone::HandLeft] {
            let (skeleton, mut pose) = setup();
            let view = Vec3::new(-0.8, -0.1, -0.6).normalize();
            let hit = grab(&skeleton, &pose, bone, Vec3::new(0.0, -0.02, 0.0));
            let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
            let knees = |pose: &Pose| {
                [Bone::ShinLeft, Bone::ShinRight, Bone::ForearmLeft]
                    .map(|bone| position(&skeleton, pose, bone))
            };
            let mut previous = knees(&pose);
            for step in 1..=800 {
                let t = step as f32 / 800.0 * 2.0 * PI;
                let at = hit.point + Vec3::new(0.0, (t.cos() - 1.0) * 0.45, 0.25 * t.sin());
                gesture.update(&skeleton, &mut pose, &looking(view, at), Some(&ground));
                let now = knees(&pose);
                for (now, before) in now.iter().zip(previous) {
                    let moved = now.distance(before);
                    assert!(moved < 0.09, "{bone:?} passo {step}: {moved}");
                }
                previous = now;
            }
        }
    }

    #[test]
    fn starting_a_drag_does_not_move_anything() {
        let (skeleton, start) = setup();
        for bone in Bone::ALL {
            let hit = grab(&skeleton, &start, bone, Vec3::new(0.01, -0.05, 0.02));
            for view in [Vec3::NEG_Z, Vec3::X, Vec3::new(1.0, -0.4, -1.0).normalize()] {
                let mut pose = start.clone();
                let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, true);
                gesture.update(&skeleton, &mut pose, &looking(view, hit.point), None);
                for other in Bone::ALL {
                    let moved = position(&skeleton, &pose, other)
                        .distance(position(&skeleton, &start, other));
                    assert!(moved < 0.002, "{bone:?} moveu {other:?} em {moved}");
                }
            }
        }
    }

    #[test]
    fn small_cursor_steps_never_make_a_limb_jump() {
        for bone in [
            Bone::HandLeft,
            Bone::HandRight,
            Bone::FootLeft,
            Bone::FootRight,
        ] {
            for view in [
                Vec3::NEG_Z,
                Vec3::NEG_X,
                Vec3::Z,
                Vec3::new(-0.6, -0.2, -0.8).normalize(),
            ] {
                let (skeleton, mut pose) = setup();
                let limb = Limb::containing(bone).unwrap();
                let hit = grab(&skeleton, &pose, bone, Vec3::new(0.0, -0.04, 0.01));
                let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
                let right = view.cross(Vec3::Y).normalize();
                let up = right.cross(view);
                let (steps, size) = (1500, 0.55);
                let mut previous = position(&skeleton, &pose, limb.lower);
                let mut worst = 0.0_f32;
                let mut shaking = 0;
                let mut last_step = Vec3::ZERO;
                for step in 1..=steps {
                    let t = step as f32 / steps as f32 * 2.0 * PI;
                    let at = hit.point
                        + right * size * (2.0 * t).sin() * 0.7
                        + up * size * (1.0 - t.cos());
                    gesture.update(&skeleton, &mut pose, &looking(view, at), None);
                    let elbow = position(&skeleton, &pose, limb.lower);
                    let step = elbow - previous;
                    worst = worst.max(step.length());
                    let reversed = step.dot(last_step) < 0.0;
                    shaking +=
                        usize::from(reversed && step.length().min(last_step.length()) > 0.01);
                    last_step = step;
                    previous = elbow;
                }
                assert!(worst < 0.11, "{bone:?} {view}: {worst}");
                assert!(shaking < 2, "{bone:?} {view}: tremeu {shaking} vezes");
            }
        }
    }

    #[test]
    fn a_still_cursor_leaves_the_limb_still() {
        let (skeleton, mut pose) = setup();
        let hit = grab(&skeleton, &pose, Bone::HandLeft, Vec3::new(0.0, -0.05, 0.0));
        let view = Vec3::NEG_Z;
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
        for offset in [
            Vec3::new(-0.5, 0.4, 0.0),
            Vec3::new(0.5, 1.2, 0.0),
            Vec3::new(-0.3, 0.7, 0.0),
        ] {
            for _ in 0..40 {
                gesture.update(
                    &skeleton,
                    &mut pose,
                    &looking(view, hit.point + offset),
                    None,
                );
            }
            let settled = position(&skeleton, &pose, Bone::ForearmLeft);
            for _ in 0..20 {
                gesture.update(
                    &skeleton,
                    &mut pose,
                    &looking(view, hit.point + offset),
                    None,
                );
                let now = position(&skeleton, &pose, Bone::ForearmLeft);
                assert!(now.distance(settled) < 0.002, "tremor em {offset}");
            }
        }
    }

    #[test]
    fn dragging_a_foot_keeps_the_sole_level() {
        let (skeleton, mut pose) = setup();
        let hit = grab(&skeleton, &pose, Bone::FootLeft, Vec3::new(0.0, -0.02, 0.1));
        let view = Vec3::NEG_X;
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
        let lifted = hit.point + Vec3::new(0.0, 0.15, 0.15);
        for _ in 0..10 {
            gesture.update(&skeleton, &mut pose, &looking(view, lifted), None);
        }
        let foot = skeleton.world_transforms(&pose)[Bone::FootLeft.index()];
        assert!(foot.transform_vector3(Vec3::Y).angle_between(Vec3::Y) < 0.02);
        assert!(foot.translation.y > 0.18);
    }

    #[test]
    fn turning_a_part_keeps_the_grabbed_point_under_the_cursor() {
        let view = Vec3::NEG_Z;
        for (bone, offset) in [
            (Bone::UpperArmLeft, Vec3::new(0.12, 0.10, 0.0)),
            (Bone::ThighRight, Vec3::new(-0.10, 0.10, 0.0)),
            (Bone::ForearmLeft, Vec3::new(0.0, 0.09, 0.0)),
        ] {
            let (skeleton, mut pose) = setup();
            let local = Vec3::new(0.0, -0.18, 0.03);
            let hit = grab(&skeleton, &pose, bone, local);
            let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, false);
            for step in 1..=20 {
                let at = hit.point + offset * step as f32 / 20.0;
                gesture.update(&skeleton, &mut pose, &looking(view, at), None);
            }
            let point = grabbed_point(&skeleton, &pose, bone, local);
            let miss = (point - hit.point - offset).reject_from(view).length();
            assert!(miss < 0.025, "{bone:?} errou por {miss}");
        }
    }

    #[test]
    fn planted_feet_stay_while_the_body_crouches() {
        let (skeleton, start) = setup();
        let mut pose = start.clone();
        let hit = grab(&skeleton, &pose, Bone::Pelvis, Vec3::new(0.0, 0.0, 0.08));
        let view = Vec3::NEG_Z;
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, view, true);
        for step in 1..=30 {
            let at = hit.point + Vec3::new(0.05, -0.35, 0.0) * step as f32 / 30.0;
            gesture.update(&skeleton, &mut pose, &looking(view, at), None);
        }
        let lowered = start.root_position.y - pose.root_position.y;
        assert!((lowered - 0.35).abs() < 1e-3);
        for foot in [Bone::FootLeft, Bone::FootRight] {
            let moved =
                position(&skeleton, &pose, foot).distance(position(&skeleton, &start, foot));
            assert!(moved < 0.004, "{foot:?} andou {moved}");
        }
        let knee = position(&skeleton, &pose, Bone::ShinLeft);
        assert!(knee.z > 0.15, "o joelho deveria ir para a frente: {knee}");
    }

    #[test]
    fn moving_the_body_carries_every_part() {
        let (skeleton, start) = setup();
        let mut pose = start.clone();
        let hit = grab(&skeleton, &pose, Bone::Pelvis, Vec3::ZERO);
        let mut gesture = Gesture::drag_part(&skeleton, &pose, hit, Vec3::NEG_Z, false);
        gesture.push(0.5);
        let shift = Vec3::new(0.3, 0.2, 0.0);
        gesture.update(
            &skeleton,
            &mut pose,
            &looking(Vec3::NEG_Z, hit.point + shift),
            None,
        );
        for bone in Bone::ALL {
            let moved = position(&skeleton, &pose, bone) - position(&skeleton, &start, bone);
            assert!(moved.distance(shift - Vec3::Z * 0.5) < 1e-4, "{bone:?}");
        }
    }

    #[test]
    fn rings_turn_by_the_angle_swept_and_stop_at_the_limits() {
        let (skeleton, start) = setup();
        let view = Vec3::NEG_X;
        let knee = position(&skeleton, &start, Bone::ShinLeft);
        let axis = turn_axes(&skeleton, &start, Bone::ShinLeft)[0].unwrap();
        let on_ring = |angle: f32| {
            knee + Quat::from_axis_angle(axis, angle) * axis.any_orthonormal_vector() * 0.2
        };
        let mut pose = start.clone();
        let mut gesture = Gesture::turn_ring(
            &skeleton,
            &pose,
            Bone::ShinLeft,
            axis,
            on_ring(0.0),
            view,
            false,
        );
        let mut turn_to = |pose: &mut Pose, angles: std::ops::RangeInclusive<i32>, sign: f32| {
            for step in angles {
                let at = on_ring(sign * step as f32 * 0.05);
                gesture.update(&skeleton, pose, &looking(view, at), None);
            }
            hinge_angles(pose.rotation(Bone::ShinLeft), [0.0, 2.6]).0
        };
        assert!((turn_to(&mut pose, 0..=20, 1.0) - 1.0).abs() < 0.01);
        assert!(turn_to(&mut pose, 20..=110, 1.0) <= 150f32.to_radians() + 1e-3);
        assert!(turn_to(&mut pose, 20..=110, 1.0) > 2.5);
    }

    #[test]
    fn swiveling_moves_the_knee_and_keeps_the_foot() {
        let (skeleton, mut pose) = setup();
        let limb = Limb::containing(Bone::FootLeft).unwrap();
        let foot = position(&skeleton, &pose, Bone::FootLeft);
        Reach::new(&skeleton, &pose, limb).move_to(&mut pose, foot + Vec3::new(0.0, 0.25, 0.1));
        let foot = position(&skeleton, &pose, Bone::FootLeft);
        let knee = position(&skeleton, &pose, Bone::ShinLeft);

        let view = Vec3::NEG_Z;
        let gap = 0.12;
        let handle = Reach::new(&skeleton, &pose, limb).elbow_handle(0.0, gap);
        let mut gesture = Gesture::swivel(&skeleton, &pose, limb, gap);
        for step in 1..=20 {
            let at = handle + Vec3::X * 0.15 * step as f32 / 20.0;
            gesture.update(&skeleton, &mut pose, &looking(view, at), None);
        }
        assert!(position(&skeleton, &pose, Bone::FootLeft).distance(foot) < 0.004);
        assert!(position(&skeleton, &pose, Bone::ShinLeft).x > knee.x + 0.08);
    }
}
