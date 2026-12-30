use std::f32::consts::TAU;

use glam::{Affine3A, Vec2, Vec3};

use crate::core::camera::OrbitCamera;
use crate::core::skeleton::{Bone, Guides};
use crate::core::version::linear;

const REFERENCE_SIDE: f32 = 512.0;
const LIMB_RADIUS: f32 = 4.0;
const POINT_RADIUS: f32 = 4.0;
const FINGER_LINE_RADIUS: f32 = 1.0;
const FINGER_POINT_RADIUS: f32 = 1.6;
const LIMB_BRIGHTNESS: f32 = 0.6;
const ROUND: usize = 32;
const TURNED_AWAY: f32 = -0.25;

const LIMBS: [[usize; 2]; 17] = [
    [1, 2],
    [1, 5],
    [2, 3],
    [3, 4],
    [5, 6],
    [6, 7],
    [1, 8],
    [8, 9],
    [9, 10],
    [1, 11],
    [11, 12],
    [12, 13],
    [1, 0],
    [0, 14],
    [14, 16],
    [0, 15],
    [15, 17],
];
const COLORS: [[u8; 3]; 18] = [
    [255, 0, 0],
    [255, 85, 0],
    [255, 170, 0],
    [255, 255, 0],
    [170, 255, 0],
    [85, 255, 0],
    [0, 255, 0],
    [0, 255, 85],
    [0, 255, 170],
    [0, 255, 255],
    [0, 170, 255],
    [0, 85, 255],
    [0, 0, 255],
    [85, 0, 255],
    [170, 0, 255],
    [255, 0, 255],
    [255, 0, 170],
    [255, 0, 85],
];
const FINGER_POINT: [u8; 3] = [0, 0, 255];

#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub position: Vec2,
    pub color: Vec3,
}

pub struct Sheet<'a> {
    pub bones: &'a [Affine3A; Bone::COUNT],
    pub guides: &'a Guides,
    pub camera: &'a OrbitCamera,
    pub aspect: f32,
    pub half: Vec2,
}

impl Sheet<'_> {
    pub fn distance(&self) -> f32 {
        let chest = self.bones[Bone::Chest.index()].translation;
        (Vec3::from(chest) - self.camera.eye()).length()
    }

    pub fn stamps(&self) -> Vec<Stamp> {
        let mut stamps = Vec::new();
        let body = self.body();
        for (limb, color) in LIMBS.into_iter().zip(COLORS) {
            if let [Some(from), Some(to)] = limb.map(|point| body[point]) {
                self.ellipse(&mut stamps, from, to, shade(color, LIMB_BRIGHTNESS));
            }
        }
        for (point, color) in body.into_iter().zip(COLORS) {
            if let Some(point) = point {
                self.dot(&mut stamps, point, POINT_RADIUS, shade(color, 1.0));
            }
        }
        for hand in [Bone::HandRight, Bone::HandLeft] {
            self.hand(&mut stamps, hand);
        }
        for stamp in &mut stamps {
            stamp.position.x /= self.aspect;
        }
        stamps
    }

    fn body(&self) -> [Option<Vec2>; 18] {
        use Bone::*;
        let joint = |bone: Bone| Vec3::from(self.bones[bone.index()].translation);
        let [nose, eye, ear] = self.guides.face;
        let other = |point: Vec3| point * Vec3::new(-1.0, 1.0, 1.0);
        let at = |bone: Bone| self.place(joint(bone));
        [
            self.on_face(nose),
            self.place((joint(UpperArmLeft) + joint(UpperArmRight)) / 2.0),
            at(UpperArmRight),
            at(ForearmRight),
            at(HandRight),
            at(UpperArmLeft),
            at(ForearmLeft),
            at(HandLeft),
            at(ThighRight),
            at(ShinRight),
            at(FootRight),
            at(ThighLeft),
            at(ShinLeft),
            at(FootLeft),
            self.on_face(other(eye)),
            self.on_face(eye),
            self.on_face(other(ear)),
            self.on_face(ear),
        ]
    }

    fn on_face(&self, point: Vec3) -> Option<Vec2> {
        let head = &self.bones[Bone::Head.index()];
        let place = head.transform_point3(point);
        let outward = head.transform_vector3(point.with_y(0.0)).normalize();
        let to_eye = (self.camera.eye() - place).normalize();
        (outward.dot(to_eye) > TURNED_AWAY)
            .then(|| self.place(place))
            .flatten()
    }

    fn hand(&self, stamps: &mut Vec<Stamp>, hand: Bone) {
        let wrist = Vec3::from(self.bones[hand.index()].translation);
        let mut points = vec![self.place(wrist)];
        let mut line = 0;
        for (digit, tip_length) in Bone::DIGITS.into_iter().zip(self.guides.tip_lengths) {
            let joints = digit.map(|bone| match hand.is_right() {
                true => self.bones[bone.counterpart().index()],
                false => self.bones[bone.index()],
            });
            let end = joints[2].transform_point3(Vec3::NEG_Y * tip_length);
            let [base, middle, tip] = joints.map(|joint| Vec3::from(joint.translation));
            let chain = [wrist, base, middle, tip, end].map(|point| self.place(point));
            for pair in chain.windows(2) {
                if let [Some(from), Some(to)] = pair {
                    self.line(stamps, *from, *to, rainbow(line as f32 / 20.0));
                }
                line += 1;
            }
            points.extend(&chain[1..]);
        }
        for point in points.into_iter().flatten() {
            let color = shade(FINGER_POINT, 1.0);
            self.dot(stamps, point, FINGER_POINT_RADIUS, color);
        }
    }

    fn place(&self, point: Vec3) -> Option<Vec2> {
        let screen = self.camera.project(point, self.aspect)?;
        Some(screen * Vec2::new(self.aspect, 1.0))
    }

    fn unit(&self) -> f32 {
        2.0 * (self.half.x * self.aspect).min(self.half.y) / REFERENCE_SIDE
    }

    fn ellipse(&self, stamps: &mut Vec<Stamp>, from: Vec2, to: Vec2, color: Vec3) {
        let along = (to - from) / 2.0;
        let across = along.normalize_or_zero().perp() * LIMB_RADIUS * self.unit();
        fan(stamps, (from + to) / 2.0, along, across, color);
    }

    fn dot(&self, stamps: &mut Vec<Stamp>, center: Vec2, radius: f32, color: Vec3) {
        let radius = radius * self.unit();
        fan(stamps, center, Vec2::X * radius, Vec2::Y * radius, color);
    }

    fn line(&self, stamps: &mut Vec<Stamp>, from: Vec2, to: Vec2, color: Vec3) {
        let side = (to - from).normalize_or_zero().perp() * FINGER_LINE_RADIUS * self.unit();
        let corners = [from + side, from - side, to + side, to - side];
        for corner in [0, 1, 2, 2, 1, 3] {
            stamps.push(Stamp {
                position: corners[corner],
                color,
            });
        }
    }
}

fn fan(stamps: &mut Vec<Stamp>, center: Vec2, along: Vec2, across: Vec2, color: Vec3) {
    let edge = |step: usize| {
        let (sin, cos) = (TAU * step as f32 / ROUND as f32).sin_cos();
        center + along * cos + across * sin
    };
    for step in 0..ROUND {
        for position in [center, edge(step), edge(step + 1)] {
            stamps.push(Stamp { position, color });
        }
    }
}

fn shade(color: [u8; 3], brightness: f32) -> Vec3 {
    Vec3::from_array(color.map(|byte| linear(f32::from(byte) / 255.0 * brightness)))
}

fn rainbow(hue: f32) -> Vec3 {
    let channel = |offset: f32| {
        let distance = ((hue + offset).fract() * 6.0 - 3.0).abs() - 1.0;
        linear(distance.clamp(0.0, 1.0))
    };
    Vec3::new(channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pose::Pose;
    use crate::core::skeleton::Skeleton;

    fn with_sheet<T>(yaw: f32, half: Vec2, check: impl Fn(Sheet) -> T) -> T {
        let skeleton = Skeleton::default();
        let mut camera = OrbitCamera::default();
        camera.yaw = yaw.to_radians();
        check(Sheet {
            bones: &skeleton.world_transforms(&Pose::neutral(&skeleton)),
            guides: &skeleton.guides(),
            camera: &camera,
            aspect: 1.5,
            half,
        })
    }

    #[test]
    fn the_right_side_of_the_body_uses_the_right_side_points() {
        with_sheet(0.0, Vec2::ONE, |sheet| {
            let body = sheet.body().map(Option::unwrap);
            for (right, left) in [(2, 5), (4, 7), (8, 11), (10, 13), (14, 15), (16, 17)] {
                assert!(body[right].x < body[left].x, "{right} e {left}");
            }
            assert!(body[0].y > body[1].y && body[1].y > body[8].y);
            assert!(body[8].y > body[9].y && body[9].y > body[10].y);
        });
    }

    #[test]
    fn only_the_visible_part_of_the_face_is_marked() {
        let face = |yaw: f32| {
            with_sheet(yaw, Vec2::ONE, |sheet| {
                let body = sheet.body();
                [0, 14, 15, 16, 17].map(|point: usize| body[point].is_some())
            })
        };
        assert_eq!(face(0.0), [true; 5]);
        assert_eq!(face(90.0), [true, false, true, false, true]);
        assert_eq!(face(-90.0), [true, true, false, true, false]);
        assert_eq!(face(180.0), [false, false, false, true, true]);
    }

    #[test]
    fn strokes_follow_the_size_of_the_frame() {
        let width = |half: Vec2| {
            with_sheet(0.0, half, |sheet| {
                let mut dot = Vec::new();
                sheet.dot(&mut dot, Vec2::ZERO, POINT_RADIUS, Vec3::ONE);
                dot[1].position.x
            })
        };
        let whole = width(Vec2::ONE);
        assert!((whole - 8.0 / 512.0).abs() < 1e-6);
        assert!((width(Vec2::splat(0.5)) - whole / 2.0).abs() < 1e-6);
    }

    #[test]
    fn finger_lines_go_around_the_color_wheel() {
        assert_eq!(rainbow(0.0), Vec3::X);
        assert!(rainbow(1.0 / 3.0).distance(Vec3::Y) < 1e-5);
        assert!(rainbow(2.0 / 3.0).distance(Vec3::Z) < 1e-5);
    }
}
