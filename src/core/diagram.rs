use std::f32::consts::TAU;

use glam::{Affine3A, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::core::camera::OrbitCamera;
use crate::core::forms::{Forms, hull, smooth_loop};
use crate::core::skeleton::{Bone, Guides};

pub const OUTLINE: f32 = 0.0028;

pub const INK: Vec3 = Vec3::splat(0.012);
const MIST: Vec3 = Vec3::splat(0.2);
const FADED: f32 = 0.2;
const PAPER: Vec3 = Vec3::splat(0.92);
const NEAR_FILL: Vec3 = Vec3::splat(0.60);
const FAR_FILL: Vec3 = Vec3::splat(0.27);
const WAIST_FILL: Vec3 = Vec3::splat(0.42);
const SELECTED: Vec3 = Vec3::new(0.10, 0.32, 0.85);
const HOVERED: Vec3 = Vec3::new(0.30, 0.50, 0.85);

const FINGER_WIDTH: f32 = 0.004;
const SHAPE_WIDTH: f32 = 0.0085;
const SHAPE_STEPS: usize = 3;
const SHAPE_LIFT: f32 = 0.006;
const SKETCH_AXIS: f32 = 0.0050;
const TRACE_LIFT: f32 = 0.007;
const NEAREST: f32 = 0.01;
const AXIS_WIDTH: f32 = 0.010;
const AXIS_LIFT: f32 = 0.13;
const TRUNK_ROOM: f32 = 1.3;
const TRUNK_LIFT: f32 = 0.02;
const FADE_DEPTH: f32 = 0.45;
const JOINT_LIFT: f32 = 2.0;
const LIMB_OVER_ELBOW: f32 = 1.25;
const HIDDEN_ELBOW: f32 = 0.95;
const FOREARM_OVER_WRIST: f32 = 1.6;
const PALM_OVER_WRIST: f32 = 3.0;
const THUMB_OVER_WRIST: f32 = 0.9;
const HIDDEN_WRIST: f32 = 0.9;
const CIRCLE_SEGMENTS: usize = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    #[default]
    Clay,
    Flat,
    Atari,
    Silhouette,
    Construction,
    Blocks,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inks {
    pub contour: Vec3,
    pub joints: Vec3,
    pub axes: Vec3,
    pub volume: Vec3,
}

impl Inks {
    pub const fn all(color: Vec3) -> Self {
        Self {
            contour: color,
            joints: color,
            axes: color,
            volume: color,
        }
    }

    pub fn limited(self) -> Self {
        let sound = |color: Vec3| match color.is_finite() {
            true => color.clamp(Vec3::ZERO, Vec3::ONE),
            false => INK,
        };
        Self {
            contour: sound(self.contour),
            joints: sound(self.joints),
            axes: sound(self.axes),
            volume: sound(self.volume),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub style: Style,
    pub thickness: f32,
    pub inks: Inks,
    pub show_axes: bool,
    pub show_volume: bool,
    pub covered: f32,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: Style::Clay,
            thickness: 1.0,
            inks: Inks::all(INK),
            show_axes: true,
            show_volume: true,
            covered: 0.35,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InkVertex {
    pub position: Vec3,
    pub color: Vec3,
}

#[derive(Clone, Copy)]
pub struct Subject<'a> {
    pub bones: &'a [Affine3A; Bone::COUNT],
    pub guides: &'a Guides,
    pub forms: &'a Forms,
    pub camera: &'a OrbitCamera,
    pub look: Look,
    pub selected: Option<Bone>,
    pub hovered: Option<Bone>,
}

const ARMS: [[Bone; 3]; 2] = {
    use Bone::*;
    [
        [UpperArmLeft, ForearmLeft, HandLeft],
        [UpperArmRight, ForearmRight, HandRight],
    ]
};
const LEGS: [[Bone; 3]; 2] = {
    use Bone::*;
    [
        [ThighLeft, ShinLeft, FootLeft],
        [ThighRight, ShinRight, FootRight],
    ]
};

impl Subject<'_> {
    pub fn fills(&self) -> [Option<Vec3>; Bone::COUNT] {
        use Bone::*;
        if matches!(
            self.look.style,
            Style::Construction | Style::Blocks | Style::Atari
        ) {
            return [Some(Vec3::ONE); Bone::COUNT];
        }
        let mut fills = [NEAR_FILL; Bone::COUNT];
        fills[Waist.index()] = WAIST_FILL;
        let mut shade = |left: &[Bone], right: &[Bone]| {
            let depth = |limb: &[Bone]| {
                let total: f32 = limb.iter().map(|bone| self.depth(self.joint(*bone))).sum();
                total / limb.len() as f32
            };
            let behind = depth(left) - depth(right);
            for (limb, behind) in [(left, behind), (right, -behind)] {
                let share = ((behind - 0.10) / 0.25).clamp(0.0, 1.0);
                let share = share * share * (3.0 - 2.0 * share);
                for bone in limb[0].branch() {
                    fills[bone.index()] = NEAR_FILL.lerp(FAR_FILL, share);
                }
            }
        };
        shade(&ARMS[0], &ARMS[1]);
        shade(&LEGS[0], &LEGS[1]);
        fills.map(Some)
    }

    pub fn ink(&self) -> Vec<InkVertex> {
        let mut ink = Vec::new();
        match self.look.style {
            Style::Clay | Style::Silhouette | Style::Blocks => {}
            Style::Flat => self.joints(&mut ink, [0.62, 0.64, 0.70, 0.64, 0.60]),
            Style::Construction => {
                self.joints(&mut ink, [1.0; 5]);
                if self.look.show_axes {
                    self.axes(&mut ink, AXIS_WIDTH);
                }
            }
            Style::Atari => self.sketch(&mut ink),
        }
        ink
    }

    fn sketch(&self, ink: &mut Vec<InkVertex>) {
        for bone in Bone::ALL {
            self.shape(ink, bone);
        }
        if self.look.show_axes {
            self.axes(ink, SKETCH_AXIS);
            self.limbs(ink);
        }
        for [shoulder, elbow, wrist] in ARMS {
            for (bone, share) in [(shoulder, 0.5), (elbow, 0.5), (wrist, 0.6)] {
                self.circle(ink, bone, share);
            }
        }
        for [hip, knee, ankle] in LEGS {
            for (bone, share) in [(hip, 0.4), (knee, 0.5), (ankle, 0.5)] {
                self.circle(ink, bone, share);
            }
        }
    }

    fn shape(&self, ink: &mut Vec<InkVertex>, bone: Bone) {
        use Bone::*;
        if bone.digit().is_some() || matches!(bone.on_left(), Root | ClavicleLeft) {
            return;
        }
        let eye = self.camera.eye();
        let (right, up) = self.camera.sides();
        let forward = self.camera.forward();
        let place = &self.bones[bone.index()];
        let points = self.forms.outline[bone.index()].iter();
        let points: Vec<Vec3> = points.map(|point| place.transform_point3(*point)).collect();
        let seen: Vec<Vec2> = points
            .iter()
            .map(|point| {
                let away = *point - eye;
                Vec2::new(away.dot(right), away.dot(up)) / away.dot(forward).max(NEAREST)
            })
            .collect();
        let corners: Vec<Vec3> = hull(&seen).into_iter().map(|index| points[index]).collect();
        if corners.len() < 3 {
            return;
        }
        let color = self.color(bone, self.faded(self.joint(bone), self.look.inks.contour));
        let line = smooth_loop(&corners, SHAPE_STEPS);
        for (index, from) in line.iter().enumerate() {
            let to = line[(index + 1) % line.len()];
            self.line(ink, [*from, to], [SHAPE_LIFT; 2], SHAPE_WIDTH, color);
        }
    }

    fn limbs(&self, ink: &mut Vec<InkVertex>) {
        let radius = |bone: Bone| self.guides.joint_radii[bone.index()] * JOINT_LIFT;
        let mut line = |from: Bone, to: Bone, width: f32| {
            let ends = [from, to];
            let color = self.faded(self.joint(from), self.look.inks.axes);
            self.line(
                ink,
                ends.map(|bone| self.joint(bone)),
                ends.map(radius),
                width,
                self.color(from, color),
            );
        };
        for [from, middle, to] in ARMS.into_iter().chain(LEGS) {
            line(from, middle, SKETCH_AXIS);
            line(middle, to, SKETCH_AXIS);
        }
        for wrist in ARMS.map(|arm| arm[2]) {
            for digit in Bone::DIGITS {
                let [base, middle, tip] = digit.map(|bone| match wrist.is_right() {
                    true => bone.counterpart(),
                    false => bone,
                });
                line(base, middle, FINGER_WIDTH);
                line(middle, tip, FINGER_WIDTH);
            }
        }
        for (digit, length) in Bone::DIGITS.into_iter().zip(self.guides.tip_lengths) {
            for tip in [digit[2], digit[2].counterpart()] {
                let end = self.bones[tip.index()].transform_point3(Vec3::NEG_Y * length);
                let color = self.faded(end, self.look.inks.axes);
                let ends = [self.joint(tip), end];
                self.line(
                    ink,
                    ends,
                    [radius(tip); 2],
                    FINGER_WIDTH,
                    self.color(tip, color),
                );
            }
        }
    }

    fn faded(&self, point: Vec3, color: Vec3) -> Vec3 {
        let far = (self.depth(point) / FADE_DEPTH).clamp(0.0, 1.0);
        color.lerp(MIST, FADED * far)
    }

    fn line(
        &self,
        ink: &mut Vec<InkVertex>,
        ends: [Vec3; 2],
        lifts: [f32; 2],
        width: f32,
        color: Vec3,
    ) {
        let along = ends[1] - ends[0];
        let bead = |end: usize| {
            let to_eye = self.camera.eye() - ends[end];
            let distance = to_eye.length();
            let to_eye = to_eye / distance;
            let lift = lifts[end].min(distance / 2.0);
            Bead {
                point: ends[end] + to_eye * lift,
                to_eye,
                side: along.cross(to_eye).normalize_or_zero(),
                radius: width / 2.0 * self.look.thickness * (1.0 - lift / distance),
                color,
            }
        };
        segment(ink, [bead(0), bead(1)]);
    }

    fn joint(&self, bone: Bone) -> Vec3 {
        self.bones[bone.index()].translation.into()
    }

    fn depth(&self, point: Vec3) -> f32 {
        (point - self.joint(Bone::Chest)).dot(self.camera.forward())
    }

    fn joints(&self, ink: &mut Vec<InkVertex>, sizes: [f32; 5]) {
        let [shoulders, elbows, wrists, knees, ankles] = sizes;
        for arm in ARMS {
            let [shoulder, elbow, wrist] = arm;
            let [knuckle, thumb] =
                [Bone::MiddleBaseLeft, Bone::ThumbTipLeft].map(|bone| match wrist.is_right() {
                    true => bone.counterpart(),
                    false => bone,
                });
            let over_elbow = [shoulder, wrist].map(|bone| (bone, LIMB_OVER_ELBOW));
            let over_wrist = [
                (elbow, FOREARM_OVER_WRIST),
                (knuckle, PALM_OVER_WRIST),
                (thumb, THUMB_OVER_WRIST),
            ];
            for (joint, share, over, hidden) in [
                (elbow, elbows, &over_elbow[..], HIDDEN_ELBOW),
                (wrist, wrists, &over_wrist[..], HIDDEN_WRIST),
            ] {
                if let Some(lift) = self.clear_lift(joint, share, over, hidden) {
                    self.lifted_circle(ink, joint, share, lift);
                }
            }
        }
        for [shoulder, ..] in ARMS {
            self.circle(ink, shoulder, shoulders);
        }
        for [_, knee, ankle] in LEGS {
            self.circle(ink, knee, knees);
            self.circle(ink, ankle, ankles);
        }
    }

    pub fn covered_ink(&self) -> Vec<InkVertex> {
        let mut ink = Vec::new();
        let look = &self.look;
        if look.covered > 0.0 {
            match look.style {
                Style::Construction if look.show_axes => self.axes(&mut ink, AXIS_WIDTH),
                Style::Atari => self.sketch(&mut ink),
                _ => {}
            }
        }
        ink
    }

    fn out_of_the_trunk(&self, point: Vec3, to_eye: Vec3) -> f32 {
        let exits = self.guides.trunk.iter().filter_map(|trunk| {
            let radii = trunk.radii * TRUNK_ROOM;
            let local = self.bones[trunk.bone.index()].inverse();
            let from = (local.transform_point3(point) - trunk.center) / radii;
            let along = local.transform_vector3(to_eye) / radii;
            let (a, b) = (along.length_squared(), from.dot(along));
            let inside = b * b - a * (from.length_squared() - 1.0);
            (inside >= 0.0).then(|| (inside.sqrt() - b) / a + TRUNK_LIFT)
        });
        exits.fold(AXIS_LIFT, f32::max)
    }

    fn axes(&self, ink: &mut Vec<InkVertex>, width: f32) {
        use Bone::*;
        let color = self.look.inks.axes;
        let chest = &self.bones[Chest.index()];
        let shoulders = [UpperArmRight, UpperArmLeft].map(|bone| {
            let radius = self.guides.joint_radii[bone.index()];
            self.joint(bone) + chest.transform_vector3(Vec3::Y) * radius
        });
        let lifts = shoulders.map(|point| {
            let to_eye = (self.camera.eye() - point).normalize();
            self.out_of_the_trunk(point, to_eye)
        });
        self.line(ink, shoulders, lifts, width, color);
        for trace in &self.forms.traces {
            let place = &self.bones[trace.bone.index()];
            let ends = trace.ends.map(|end| place.transform_point3(end));
            let normal = place.transform_vector3(trace.normal);
            if normal.dot(self.camera.eye() - ends[0]) > 0.0 {
                self.line(ink, ends, [TRACE_LIFT; 2], width, color);
            }
        }
    }

    fn color(&self, bone: Bone, color: Vec3) -> Vec3 {
        if self.selected == Some(bone) {
            SELECTED
        } else if self.hovered == Some(bone) {
            HOVERED
        } else {
            color
        }
    }

    fn clear_lift(&self, bone: Bone, share: f32, over: &[(Bone, f32)], hidden: f32) -> Option<f32> {
        let joint = self.joint(bone);
        let body = self.guides.joint_radii[bone.index()];
        let to_eye = (self.camera.eye() - joint).normalize();
        let mut lift = body * JOINT_LIFT;
        for (neighbor, thickness) in over {
            let toward = (self.joint(*neighbor) - joint).normalize().dot(to_eye);
            if toward > hidden {
                return None;
            }
            if toward > 0.0 {
                let across = (1.0 - toward * toward).sqrt();
                lift = lift.max(body * (thickness + share * toward) / across);
            }
        }
        Some(lift)
    }

    fn circle(&self, ink: &mut Vec<InkVertex>, bone: Bone, share: f32) {
        let lift = self.guides.joint_radii[bone.index()] * JOINT_LIFT;
        self.lifted_circle(ink, bone, share, lift);
    }

    fn lifted_circle(&self, ink: &mut Vec<InkVertex>, bone: Bone, share: f32, lift: f32) {
        let joint = self.joint(bone);
        let body = self.guides.joint_radii[bone.index()];
        let to_eye = self.camera.eye() - joint;
        let distance = to_eye.length();
        let lift = lift.min(distance / 2.0);
        let to_eye = to_eye / distance;
        let bead = Bead {
            point: joint + to_eye * lift,
            to_eye,
            side: Vec3::ZERO,
            radius: body * share * (1.0 - lift / distance),
            color: self.look.inks.joints,
        };
        let line = OUTLINE * self.look.thickness * self.camera.view_height_at(bead.point);
        let paper = match self.look.style {
            Style::Construction => Vec3::ONE,
            _ => PAPER,
        };
        if self.look.style != Style::Atari {
            ring(ink, &bead, 0.0, bead.radius, self.color(bone, paper));
        }
        ring(ink, &bead, bead.radius, bead.radius + line, bead.color);
    }
}

struct Bead {
    point: Vec3,
    to_eye: Vec3,
    side: Vec3,
    radius: f32,
    color: Vec3,
}

fn segment(ink: &mut Vec<InkVertex>, [from, to]: [Bead; 2]) {
    let corner = |bead: &Bead, side: f32| InkVertex {
        position: bead.point + bead.side * bead.radius * side,
        color: bead.color,
    };
    let [a, b] = [corner(&from, 1.0), corner(&from, -1.0)];
    let [c, d] = [corner(&to, 1.0), corner(&to, -1.0)];
    ink.extend([a, b, c, c, b, d]);
    for bead in [from, to] {
        ring(ink, &bead, 0.0, bead.radius, bead.color);
    }
}

fn ring(ink: &mut Vec<InkVertex>, bead: &Bead, inner: f32, outer: f32, color: Vec3) {
    let right = bead.to_eye.any_orthonormal_vector();
    let up = bead.to_eye.cross(right);
    let at = |segment: usize, radius: f32| {
        let (sin, cos) = (TAU * segment as f32 / CIRCLE_SEGMENTS as f32).sin_cos();
        InkVertex {
            position: bead.point + (right * cos + up * sin) * radius,
            color,
        }
    };
    for segment in 0..CIRCLE_SEGMENTS {
        let [a, b] = [at(segment, inner), at(segment, outer)];
        let [c, d] = [at(segment + 1, inner), at(segment + 1, outer)];
        ink.extend([a, b, d]);
        if inner > 0.0 {
            ink.extend([a, d, c]);
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;
    use crate::core::pose::Pose;
    use crate::core::skeleton::Skeleton;
    use crate::mannequin::Body;

    fn with_subject<T>(pose: &Pose, yaw: f32, style: Style, check: impl Fn(Subject) -> T) -> T {
        let body = Body::new(&Default::default());
        let mut camera = OrbitCamera::default();
        camera.yaw = yaw.to_radians();
        check(Subject {
            bones: &body.skeleton.world_transforms(pose),
            guides: &body.skeleton.guides(),
            forms: &body.forms,
            camera: &camera,
            look: Look {
                style,
                ..Look::default()
            },
            selected: None,
            hovered: None,
        })
    }

    #[test]
    fn only_the_farther_limb_is_darkened() {
        let pose = Pose::neutral(&Skeleton::default());
        let fill = |yaw: f32, bone: Bone| {
            with_subject(&pose, yaw, Style::Flat, |subject| {
                subject.fills()[bone.index()].unwrap()
            })
        };
        assert_eq!(fill(0.0, Bone::ShinLeft), fill(0.0, Bone::ShinRight));
        assert_eq!(fill(90.0, Bone::ForearmLeft), NEAR_FILL);
        assert_eq!(fill(90.0, Bone::ForearmRight), FAR_FILL);
        assert_eq!(fill(90.0, Bone::RingTipRight), FAR_FILL);
        assert_eq!(fill(90.0, Bone::ToesRight), fill(90.0, Bone::ShinRight));
        assert!(fill(90.0, Bone::ToesRight).x < fill(90.0, Bone::ToesLeft).x);
        assert_eq!(fill(-90.0, Bone::ForearmLeft), FAR_FILL);
        assert_eq!(fill(90.0, Bone::Chest), NEAR_FILL);
    }

    #[test]
    fn the_sketch_passes_through_every_joint_of_the_limbs() {
        let mut pose = Pose::neutral(&Skeleton::default());
        pose.set_rotation(Bone::ForearmLeft, Quat::from_rotation_x(-1.5));
        with_subject(&pose, 40.0, Style::Atari, |subject| {
            let seen = |point: Vec3| subject.camera.project(point, 1.0).unwrap();
            let ink: Vec<Vec2> = subject.ink().iter().map(|v| seen(v.position)).collect();
            let limbs = ARMS.into_iter().flat_map(|arm| arm[0].branch());
            for bone in limbs.chain(LEGS.into_iter().flatten()) {
                let joint = seen(subject.joint(bone));
                let close = ink.iter().any(|point| point.distance(joint) < 0.01);
                assert!(close, "{bone:?} sem traço");
            }
        });
    }

    #[test]
    fn sketched_shapes_wrap_their_part_from_any_side() {
        let pose = Pose::neutral(&Skeleton::default());
        for yaw in [0.0, 40.0, 90.0, 180.0] {
            with_subject(&pose, yaw, Style::Atari, |subject| {
                for bone in [Bone::Head, Bone::Chest, Bone::Pelvis, Bone::ShinLeft] {
                    let mut ink = Vec::new();
                    subject.shape(&mut ink, bone);
                    let seen = |point: Vec3| subject.camera.project(point, 1.0).unwrap();
                    let line: Vec<Vec2> = ink.iter().map(|v| seen(v.position)).collect();
                    let bounds = |points: &[Vec2]| {
                        let low = points.iter().copied().fold(Vec2::MAX, Vec2::min);
                        let high = points.iter().copied().fold(Vec2::MIN, Vec2::max);
                        (low, high)
                    };
                    let place = subject.bones[bone.index()];
                    let part = subject.forms.outline[bone.index()].iter();
                    let part: Vec<Vec2> = part
                        .map(|point| seen(place.transform_point3(*point)))
                        .collect();
                    let ((a, b), (c, d)) = (bounds(&line), bounds(&part));
                    assert!(a.distance(c) < 0.03 && b.distance(d) < 0.03, "{bone:?}");
                }
            });
        }
    }

    #[test]
    fn farther_limbs_are_sketched_lighter() {
        let pose = Pose::neutral(&Skeleton::default());
        with_subject(&pose, 90.0, Style::Atari, |subject| {
            let color = |bone: Bone| subject.faded(subject.joint(bone), INK).x;
            assert!(color(Bone::ForearmLeft) < color(Bone::ForearmRight));
        });
    }

    #[test]
    fn each_group_of_lines_has_its_own_color() {
        let pose = Pose::neutral(&Skeleton::default());
        let inks = Inks {
            contour: Vec3::X,
            joints: Vec3::Y,
            axes: Vec3::Z,
            volume: Vec3::ONE,
        };
        with_subject(&pose, 20.0, Style::Construction, |subject| {
            let colors = |show_axes: bool| {
                let look = Look {
                    inks,
                    show_axes,
                    ..subject.look
                };
                let ink = Subject { look, ..subject }.ink();
                [inks.joints, inks.axes].map(|color| ink.iter().any(|v| v.color == color))
            };
            assert_eq!(colors(true), [true, true]);
            assert_eq!(colors(false), [true, false]);
        });
    }

    #[test]
    fn the_guide_lines_follow_the_visible_side_and_no_part_cuts_its_own() {
        let body = Body::new(&Default::default());
        let mut poses = vec![Pose::neutral(&body.skeleton)];
        for posture in crate::core::posture::GROUPS
            .iter()
            .flat_map(|(_, all)| *all)
        {
            poses.push(posture.pose(&body.skeleton, &body.ground));
        }
        for pose in &poses {
            for yaw in [0.0, 50.0, 90.0, 180.0, 270.0] {
                with_subject(pose, yaw, Style::Construction, |subject| {
                    let eye = subject.camera.eye();
                    let mut seen = 0;
                    for trace in body.forms.traces.iter().step_by(5) {
                        let place = subject.bones[trace.bone.index()];
                        let point = place.transform_point3(trace.ends[0]);
                        let to_eye = (eye - point).normalize();
                        let facing = place.transform_vector3(trace.normal).dot(to_eye);
                        if facing < 0.25 {
                            continue;
                        }
                        seen += 1;
                        let ray = crate::core::picking::Ray {
                            origin: point + to_eye * TRACE_LIFT,
                            direction: to_eye,
                        };
                        let part = body.parts.iter().find(|part| part.bone == trace.bone);
                        let hit = ray
                            .transformed(&place.inverse())
                            .hit_mesh(&part.unwrap().mesh);
                        assert!(hit.is_none(), "{:?} a {yaw}°", trace.bone);
                    }
                    assert!(seen > 4, "{seen} pedaços de linha a {yaw}°");
                });
            }
        }
    }

    #[test]
    fn the_elbow_disc_rises_over_a_forearm_that_comes_forward_until_it_hides() {
        let mut pose = Pose::neutral(&Skeleton::default());
        pose.set_rotation(Bone::UpperArmLeft, Quat::IDENTITY);
        let mut lift = |flex: f32| {
            let turn = Quat::from_rotation_x(-flex.to_radians());
            pose.set_rotation(Bone::ForearmLeft, turn);
            with_subject(&pose, 0.0, Style::Flat, |subject| {
                let mut camera = *subject.camera;
                camera.pitch = 0.0;
                camera.target = subject.joint(Bone::ForearmLeft);
                let subject = Subject {
                    camera: &camera,
                    ..subject
                };
                let [shoulder, elbow, wrist] = ARMS[0];
                let over = [shoulder, wrist].map(|bone| (bone, LIMB_OVER_ELBOW));
                subject.clear_lift(elbow, 0.64, &over, HIDDEN_ELBOW)
            })
        };
        let radius = Skeleton::default().guides().joint_radii[Bone::ForearmLeft.index()];
        assert_eq!(lift(0.0), Some(radius * JOINT_LIFT));
        let (half, more) = (lift(45.0).unwrap(), lift(60.0).unwrap());
        assert!(radius * JOINT_LIFT < half && half < more);
        assert_eq!(lift(90.0), None);
    }

    #[test]
    fn the_wrist_disc_hides_only_behind_a_hand_that_points_at_the_camera() {
        let mut pose = Pose::neutral(&Skeleton::default());
        for arm in ARMS {
            pose.set_rotation(arm[0], Quat::IDENTITY);
            pose.set_rotation(arm[1], Quat::IDENTITY);
        }
        let mut discs = |bend: f32| {
            for arm in ARMS {
                let turn = Quat::from_rotation_x(-bend.to_radians());
                pose.set_rotation(arm[2], turn);
            }
            with_subject(&pose, 0.0, Style::Flat, |subject| {
                let mut camera = *subject.camera;
                camera.pitch = 0.0;
                let subject = Subject {
                    camera: &camera,
                    ..subject
                };
                let circle = {
                    let mut ink = Vec::new();
                    subject.circle(&mut ink, Bone::HandLeft, 0.7);
                    ink.len()
                };
                let mut ink = Vec::new();
                subject.joints(&mut ink, [0.62, 0.64, 0.70, 0.64, 0.60]);
                ink.len() / circle
            })
        };
        assert_eq!(discs(0.0), 10);
        assert_eq!(discs(90.0), 8);
    }

    #[test]
    fn a_limb_pointing_at_the_camera_never_breaks_the_drawing() {
        let mut pose = Pose::neutral(&Skeleton::default());
        for degrees in [0.0, 89.9, 90.0] {
            let toward = Quat::from_rotation_x(-f32::to_radians(degrees));
            pose.set_rotation(Bone::UpperArmLeft, toward);
            pose.set_rotation(Bone::ForearmLeft, Quat::IDENTITY);
            for style in [Style::Flat, Style::Atari, Style::Construction] {
                with_subject(&pose, 0.0, style, |subject| {
                    let mut camera = *subject.camera;
                    camera.orbit(Vec2::new(0.0, -0.066));
                    let ink = Subject {
                        camera: &camera,
                        ..subject
                    }
                    .ink();
                    assert!(ink.iter().all(|vertex| vertex.position.is_finite()));
                    assert_eq!(ink.len() % 3, 0);
                });
            }
        }
    }
}
