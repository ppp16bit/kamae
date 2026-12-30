use std::f32::consts::{FRAC_PI_2, PI};
use std::rc::Rc;

use glam::{Affine3A, Quat, Vec2, Vec3};

use crate::core::blocks::{Along, block};
use crate::core::collide::extremes;
use crate::core::forms::{Forms, Trace};
use crate::core::gesture::Hit;
use crate::core::ground::Ground;
use crate::core::limits::THUMB_FRAME;
use crate::core::mesh::{Loft, Mesh, Section, Surface, Vertex, section};
use crate::core::picking::Ray;
use crate::core::proportions::{Proportions, Size};
use crate::core::skeleton::{ANKLE_HEIGHT, Bone, Skeleton, TOES};

const PELVIS_TILT: f32 = 14.0;
const RIBS_TILT: f32 = -9.0;
const WAIST_FORWARD: f32 = 0.006;

pub struct Part {
    pub bone: Bone,
    pub mesh: Mesh,
    pub blocks: Mesh,
    traces: Vec<Trace>,
    center: Vec3,
    radius: f32,
}

impl Part {
    fn new(bone: Bone, mesh: Mesh) -> Self {
        let traces = traces(bone, &mesh);
        let mesh = mesh.only(|surface| surface != Surface::Trace);
        let points = || mesh.vertices.iter().map(|vertex| vertex.position);
        let min = points().fold(Vec3::MAX, Vec3::min);
        let max = points().fold(Vec3::MIN, Vec3::max);
        let center = min.midpoint(max);
        let radius = points().map(|p| p.distance(center)).fold(0.0, f32::max);
        Self {
            bone,
            blocks: blocks(bone, &mesh),
            traces,
            mesh,
            center,
            radius,
        }
    }
}

pub struct Body {
    pub proportions: Proportions,
    pub skeleton: Skeleton,
    pub parts: Vec<Part>,
    pub ground: Ground,
    pub forms: Rc<Forms>,
}

impl Body {
    pub fn new(proportions: &Proportions) -> Self {
        let parts = build(proportions);
        let ground = ground(&parts);
        Self {
            proportions: *proportions,
            skeleton: Skeleton::new(proportions),
            forms: Rc::new(forms(&parts, &ground)),
            ground,
            parts,
        }
    }
}

pub fn pick(parts: &[Part], world: &[Affine3A; Bone::COUNT], ray: &Ray) -> Option<Hit> {
    parts
        .iter()
        .filter_map(|part| {
            let local = ray.transformed(&world[part.bone.index()].inverse());
            if local.distance(part.center) > part.radius {
                return None;
            }
            let distance = local.hit_mesh(&part.mesh)?;
            Some((part.bone, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(bone, distance)| Hit {
            bone,
            point: ray.at(distance),
        })
}

pub fn ground(parts: &[Part]) -> Ground {
    let mut outline = vec![Vec::new(); Bone::COUNT];
    for part in parts {
        let vertices = part.mesh.vertices.iter();
        let points: Vec<Vec3> = vertices.map(|vertex| vertex.position).collect();
        outline[part.bone.index()] = extremes(&points, 160);
    }
    Ground::new(outline)
}

pub fn forms(parts: &[Part], ground: &Ground) -> Forms {
    Forms {
        outline: Bone::ALL.map(|bone| ground.points(bone).to_vec()).to_vec(),
        traces: parts
            .iter()
            .flat_map(|part| part.traces.iter().copied())
            .collect(),
    }
}

fn traces(bone: Bone, mesh: &Mesh) -> Vec<Trace> {
    let lines = mesh.only(|surface| surface == Surface::Trace);
    let steps = lines.indices.as_chunks::<6>().0.iter();
    steps
        .map(|[a, c, b, _, _, d]| {
            let [a, b, c, d] = [a, b, c, d].map(|index| lines.vertices[*index as usize]);
            Trace {
                bone,
                ends: [
                    a.position.midpoint(b.position),
                    c.position.midpoint(d.position),
                ],
                normal: (a.normal + c.normal).normalize(),
            }
        })
        .collect()
}

fn blocks(bone: Bone, mesh: &Mesh) -> Mesh {
    use Bone::*;
    let form = mesh.only(|surface| matches!(surface, Surface::Body | Surface::Waist));
    let (along, cuts, has_middle): (Along, &[f32], bool) = match bone.on_left() {
        Root => return Mesh::default(),
        Head => (Along::Y, &[0.05, 0.28, 0.60, 0.94], true),
        Neck => (Along::Y, &[0.15, 0.85], false),
        Chest => (Along::Y, &[0.12, 0.42, 0.92], true),
        Waist => (Along::Y, &[0.22, 0.78], false),
        Pelvis => (Along::Y, &[0.12, 0.45, 0.90], true),
        ClavicleLeft => (Along::X, &[0.12, 0.88], false),
        UpperArmLeft | ThighLeft => (Along::Y, &[0.06, 0.62, 0.90], false),
        ForearmLeft | ShinLeft => (Along::Y, &[0.06, 0.66, 0.92], false),
        FootLeft => (Along::Z, &[0.08, 0.42, 0.95], false),
        ToesLeft => (Along::Z, &[0.10, 0.80], false),
        _ => (Along::Y, &[0.12, 0.88], false),
    };
    let is_knob = matches!(
        bone.on_left(),
        UpperArmLeft | ForearmLeft | HandLeft | ThighLeft | ShinLeft | FootLeft
    );
    let knob = mesh.only(|surface| is_knob && surface == Surface::Joint);
    let boxes = block(&form, along, cuts, has_middle);
    if bone.digit().is_some() {
        let faces = boxes.only(|surface| surface == Surface::Block);
        return faces.surfaced(Surface::Knob);
    }
    boxes.with(knob.surfaced(Surface::Knob))
}

pub fn build(proportions: &Proportions) -> Vec<Part> {
    use Bone::*;
    let Proportions {
        head: head_size,
        torso,
        shoulders,
        hips,
        arms,
        hands,
        legs,
        feet,
    } = proportions;
    let trunk = |size: &Size| Vec3::new(size.width, size.length, size.width.sqrt());
    let neck_width = torso.width.sqrt();
    let hand_depth = hands.width.sqrt();
    let hand_section = Vec3::new(hand_depth, 1.0, hands.width);
    let wrist = arms.width.min(hand_depth);

    let standard = Skeleton::default();
    let skeleton = Skeleton::new(proportions);
    let length = |bone: Bone| standard.offset(bone).length();
    let sphere = |bone: Bone| joint(Vec3::splat(skeleton.guides().joint_radii[bone.index()]));
    let stretch = |[old, new]: [f32; 2], mesh: Mesh, section: Vec3, [start, end]: [f32; 2]| {
        let direction = (extent(&mesh)[0] + extent(&mesh)[1]).signum();
        let ends = extent(&mesh).map(|y| y * direction);
        let near = ends[0].min(ends[1]) * start;
        let far = new - (old - ends[0].max(ends[1])) * end;
        let (top, bottom) = (near * direction, far * direction);
        mesh.scaled(section)
            .spanning(top.max(bottom), top.min(bottom))
    };
    let between = |next: Bone, mesh: Mesh, section: Vec3, ends: [f32; 2]| {
        let lengths = [length(next), skeleton.offset(next).length()];
        stretch(lengths, mesh, section, ends)
    };
    let limb = |next: Bone, mesh: Mesh, width: f32| {
        between(next, mesh, Vec3::new(width, 1.0, width), [width; 2])
    };
    let tip = |mesh: Mesh, section: Vec3| {
        let [bottom, top] = extent(&mesh);
        mesh.scaled(section)
            .spanning(top * hand_depth, bottom * hands.length)
    };

    let mut parts = vec![
        Part::new(Pelvis, pelvis().scaled(trunk(hips))),
        Part::new(Waist, waist(hips.length, torso)),
        Part::new(Chest, rib_cage().scaled(trunk(torso))),
        Part::new(
            Neck,
            sphere(Neck).with(limb(Head, neck(length(Head)), neck_width)),
        ),
        Part::new(Head, sphere(Head).with(head().scaled(trunk(head_size)))),
    ];
    for (side, clavicle_bone, arm, leg) in [
        (
            1.0,
            ClavicleLeft,
            [UpperArmLeft, ForearmLeft, HandLeft],
            [ThighLeft, ShinLeft, FootLeft, ToesLeft],
        ),
        (
            -1.0,
            ClavicleRight,
            [UpperArmRight, ForearmRight, HandRight],
            [ThighRight, ShinRight, FootRight, ToesRight],
        ),
    ] {
        let [upper_arm_bone, forearm_bone, hand] = arm;
        let [thigh_bone, shin_bone, foot_bone, toes_bone] = leg;
        let upper_arm = upper_arm(side, length(forearm_bone));
        let forearm = forearm(side, length(hand));
        let knuckles = [&standard, &skeleton].map(|s| -s.offset(MiddleBaseLeft).y);
        let palm = palm(knuckles[0]);
        let thigh = thigh(side, length(shin_bone));
        let shin = shin(side, length(foot_bone));
        let foot_size = Vec3::new(feet.width, 1.0, feet.length);
        parts.extend([
            Part::new(
                clavicle_bone,
                clavicle(side, skeleton.offset(upper_arm_bone), shoulders.length),
            ),
            Part::new(
                upper_arm_bone,
                sphere(upper_arm_bone).with(limb(forearm_bone, upper_arm, arms.width)),
            ),
            Part::new(
                forearm_bone,
                sphere(forearm_bone).with(limb(hand, forearm, arms.width)),
            ),
            Part::new(
                hand,
                sphere(hand).with(stretch(knuckles, palm, hand_section, [wrist, hand_depth])),
            ),
            Part::new(
                thigh_bone,
                sphere(thigh_bone).with(limb(shin_bone, thigh, legs.width)),
            ),
            Part::new(
                shin_bone,
                sphere(shin_bone).with(limb(foot_bone, shin, legs.width)),
            ),
            Part::new(
                foot_bone,
                sphere(foot_bone).with(foot(side).scaled(foot_size)),
            ),
            Part::new(toes_bone, toes(side).scaled(foot_size)),
        ]);
        for (digit, bones) in Bone::DIGITS.into_iter().enumerate() {
            let bones = bones.map(|bone| if side < 0.0 { bone.counterpart() } else { bone });
            let section = if digit == 0 {
                Vec3::new(hand_depth, 1.0, hand_depth)
            } else {
                hand_section
            };
            let radius = |joint: usize| standard.guides().joint_radii[bones[joint].index()];
            let turn = |mesh: Mesh| match digit {
                0 => mesh.rotated(Quat::from_rotation_y(side * THUMB_FRAME)),
                _ => mesh,
            };
            for joint in 0..2 {
                let radii = [radius(joint), radius(joint + 1)];
                let long = length(bones[joint + 1]);
                let mesh = match (digit, joint) {
                    (0, 0) => thumb_root(long, radii),
                    _ => turn(phalanx(side, long, radii)),
                };
                let ball = joint_ball(radii[0]).scaled(section);
                let mesh = between(bones[joint + 1], mesh, section, [hand_depth; 2]);
                parts.push(Part::new(bones[joint], ball.with(mesh)));
            }
            let long = standard.guides().tip_lengths[digit];
            let mesh = turn(fingertip(side, long, radius(2)));
            let ball = joint_ball(radius(2)).scaled(section);
            parts.push(Part::new(bones[2], ball.with(tip(mesh, section))));
        }
    }
    parts
}

fn extent(mesh: &Mesh) -> [f32; 2] {
    let heights = || mesh.vertices.iter().map(|vertex| vertex.position.y);
    [
        heights().fold(f32::MAX, f32::min),
        heights().fold(f32::MIN, f32::max),
    ]
}

fn joint(radii: Vec3) -> Mesh {
    Mesh::ellipsoid(Vec3::ZERO, radii).surfaced(Surface::Joint)
}

fn joint_ball(radius: f32) -> Mesh {
    joint(Vec3::splat(radius))
}

fn pelvis() -> Mesh {
    let hips = Loft::new(
        &[
            section(0.060, [0.126, 0.068], [0.0, 0.004], 2.8),
            section(0.020, [0.142, 0.084], [0.0, -0.007], 2.8),
            section(-0.035, [0.138, 0.092], [0.0, -0.022], 2.6),
            section(-0.080, [0.094, 0.070], [0.0, -0.022], 2.5),
        ],
        0.022,
        0.022,
    );
    let center = Mesh::trace(&hips.path(Vec2::new(-1.0, 0.0), Vec2::new(4.0, 0.0)));
    let legs = [-1.0, 1.0].map(|side| {
        let mut line = hips.trace(|t| {
            let across = 1.0 - 0.9 * t;
            Vec2::new(0.2 + 3.9 * t, side * across.atan())
        });
        for vertex in &mut line {
            vertex.position.z += 0.030;
        }
        Mesh::contour(&line)
    });
    let back = Mesh::trace(&hips.path(Vec2::new(-1.0, PI), Vec2::new(4.0, PI)));
    let lines = [center, back].into_iter();
    let lines = lines.chain(wrapped(&hips, 0.7)).chain(legs);
    let mesh = lines.fold(hips.mesh, Mesh::with);
    mesh.rotated(Quat::from_rotation_x(PELVIS_TILT.to_radians()))
}

fn waist(hips_length: f32, torso: &Size) -> Mesh {
    let top = 0.168 * torso.length;
    let bottom = -0.068 * hips_length;
    let center = Vec3::new(0.0, top.midpoint(bottom), WAIST_FORWARD);
    let half_height = (top - bottom) / 2.0;
    let radii = Vec3::new(0.114 * torso.width, half_height, 0.080 * torso.width.sqrt());
    let line = |side: f32| -> Vec<Vertex> {
        let points = (2..=22).map(|step| {
            let (sin, cos) = (PI * step as f32 / 24.0).sin_cos();
            let direction = Vec3::new(0.0, cos, side * sin);
            Vertex {
                position: center + direction * radii,
                normal: (direction / radii).normalize(),
                surface: Surface::Contour,
            }
        });
        points.collect()
    };
    Mesh::ellipsoid(center, radii)
        .surfaced(Surface::Waist)
        .with(Mesh::trace(&line(1.0)))
        .with(Mesh::trace(&line(-1.0)))
}

fn rib_cage() -> Mesh {
    let ribs = Loft::new(
        &[
            section(0.085, [0.143, 0.104], [0.0, -0.002], 2.2),
            section(0.060, [0.143, 0.104], [0.0, 0.002], 2.2),
        ],
        0.215,
        0.115,
    );
    let center = Mesh::trace(&ribs.path(Vec2::new(-1.4, 0.0), Vec2::new(1.4, 0.0)));
    let back = Mesh::trace(&ribs.path(Vec2::new(-1.2, PI), Vec2::new(1.4, PI)));
    let around = wrapped(&ribs, 1.4);
    let sides = [-FRAC_PI_2, FRAC_PI_2]
        .map(|angle| Mesh::contour(&ribs.path(Vec2::new(-0.6, angle), Vec2::new(1.4, angle))));
    let lines = [center, back].into_iter().chain(around).chain(sides);
    lines
        .fold(ribs.mesh, Mesh::with)
        .rotated(Quat::from_rotation_x(RIBS_TILT.to_radians()))
}

fn wrapped(form: &Loft, height: f32) -> [Mesh; 2] {
    [[-FRAC_PI_2, FRAC_PI_2], [FRAC_PI_2, PI + FRAC_PI_2]]
        .map(|[from, to]| Mesh::trace(&form.path(Vec2::new(height, from), Vec2::new(height, to))))
}

fn neck(length: f32) -> Mesh {
    Loft::new(
        &[
            section(length * 0.95, [0.047, 0.050], [0.0, 0.030], 2.0),
            section(length * 0.45, [0.046, 0.049], [0.0, 0.015], 2.0),
            section(0.0, [0.054, 0.056], [0.0, 0.0], 2.0),
        ],
        0.015,
        0.020,
    )
    .mesh
}

fn head() -> Mesh {
    const EYES: usize = 1;
    let skull = Loft::new(
        &[
            section(0.130, [0.0775, 0.100], [0.0, -0.003], 2.1),
            section(0.080, [0.0755, 0.097], [0.0, 0.001], 2.2),
            section(0.030, [0.066, 0.080], [0.0, 0.016], 2.2),
            section(-0.005, [0.050, 0.055], [0.0, 0.036], 2.3),
            section(-0.026, [0.030, 0.028], [0.0, 0.058], 2.3),
        ],
        0.065,
        0.009,
    );
    let mark = |path: Vec<Vertex>| Mesh::ribbon(&path, 0.0016, 0.0006).surfaced(Surface::Mark);
    let (eyes, center) = (skull.ring(EYES, FRAC_PI_2), skull.meridian());
    let contours = Mesh::contour(&eyes).with(Mesh::contour(&center));
    skull
        .mesh
        .with(mark(eyes))
        .with(mark(center))
        .with(contours)
}

fn clavicle(side: f32, to_shoulder: Vec3, thickness: f32) -> Mesh {
    let length = to_shoulder.length();
    Loft::new(
        &[
            section(-0.005, [0.017, 0.018], [0.0, 0.0], 2.0),
            section(-length * 0.45, [0.021, 0.022], [side * 0.004, 0.004], 2.2),
            section(0.0255 - length, [0.027, 0.032], [side * 0.004, 0.0], 2.4),
        ],
        0.012,
        0.015,
    )
    .mesh
    .scaled(Vec3::new(thickness, 1.0, thickness))
    .rotated(Quat::from_rotation_arc(
        Vec3::NEG_Y,
        to_shoulder.normalize(),
    ))
}

fn upper_arm(side: f32, length: f32) -> Mesh {
    let limb = Loft::new(
        &[
            section(-length * 0.13, [0.047, 0.051], [side * 0.006, 0.0], 2.1),
            section(-length * 0.28, [0.047, 0.051], [side * 0.007, 0.0], 2.1),
            section(-length * 0.58, [0.038, 0.046], [side * 0.001, 0.004], 2.1),
            section(-length * 0.88, [0.034, 0.034], [0.0, 0.0], 2.1),
        ],
        0.034,
        0.012,
    );
    let around = Mesh::contour(&limb.ring(0, PI));
    limb.mesh.with(around)
}

fn forearm(side: f32, length: f32) -> Mesh {
    let limb = Loft::new(
        &[
            section(-length * 0.12, [0.030, 0.031], [0.0, 0.0], 2.0),
            section(-length * 0.34, [0.039, 0.042], [side * 0.005, 0.003], 2.1),
            section(-length * 0.65, [0.029, 0.034], [side * 0.002, 0.001], 2.2),
            section(-length * 0.91, [0.020, 0.027], [0.0, 0.0], 2.4),
        ],
        0.012,
        0.008,
    );
    let around = Mesh::contour(&limb.ring(1, PI));
    limb.mesh.with(around)
}

fn palm(length: f32) -> Mesh {
    Loft::new(
        &[
            section(-length * 0.18, [0.015, 0.027], [0.0, 0.0], 2.8),
            section(-length * 0.55, [0.016, 0.039], [0.0, 0.001], 3.0),
            section(-length * 0.90, [0.013, 0.041], [0.0, 0.0], 3.2),
        ],
        0.008,
        0.006,
    )
    .mesh
}

fn thumb_root(length: f32, [from, to]: [f32; 2]) -> Mesh {
    Loft::new(
        &[
            section(-length * 0.05, [from * 1.10, from * 1.20], [0.0, 0.0], 2.1),
            section(-length * 0.45, [from * 1.18, from * 1.30], [0.0, 0.0], 2.1),
            section(-length + to * 0.5, [to * 0.98, to * 1.02], [0.0, 0.0], 2.1),
        ],
        from * 0.8,
        to * 0.35,
    )
    .mesh
}

fn phalanx(side: f32, length: f32, [from, to]: [f32; 2]) -> Mesh {
    let belly = -side * from * 0.08;
    Loft::new(
        &[
            section(-from * 0.45, [from * 0.95, from * 0.97], [0.0, 0.0], 2.3),
            section(-length * 0.5, [from * 0.92, from * 0.93], [belly, 0.0], 2.3),
            section(-length + to * 0.5, [to * 0.94, to * 0.98], [0.0, 0.0], 2.3),
        ],
        from * 0.3,
        to * 0.3,
    )
    .mesh
}

fn fingertip(side: f32, length: f32, radius: f32) -> Mesh {
    let pad = -side * radius * 0.10;
    let nail = Mesh::ellipsoid(
        Vec3::new(side * radius * 0.70, -length * 0.60, 0.0),
        Vec3::new(radius * 0.20, length * 0.20, radius * 0.62),
    )
    .surfaced(Surface::Joint);
    Loft::new(
        &[
            section(
                -radius * 0.45,
                [radius * 0.95, radius * 0.98],
                [0.0, 0.0],
                2.3,
            ),
            section(
                -length * 0.50,
                [radius * 0.92, radius * 1.00],
                [pad, 0.0],
                2.3,
            ),
            section(
                radius * 0.8 - length,
                [radius * 0.68, radius * 0.80],
                [pad, 0.0],
                2.2,
            ),
        ],
        radius * 0.3,
        radius * 0.8,
    )
    .mesh
    .with(nail)
}

fn thigh(side: f32, length: f32) -> Mesh {
    let limb = Loft::new(
        &[
            section(-length * 0.17, [0.072, 0.080], [side * 0.005, 0.004], 2.1),
            section(-length * 0.32, [0.071, 0.079], [side * 0.005, 0.012], 2.1),
            section(-length * 0.65, [0.056, 0.061], [side * 0.002, 0.012], 2.1),
            section(-length * 0.90, [0.047, 0.048], [0.0, 0.002], 2.2),
        ],
        0.060,
        0.014,
    );
    let around = Mesh::contour(&limb.ring(0, PI));
    limb.mesh.with(around)
}

fn shin(side: f32, length: f32) -> Mesh {
    let limb = Loft::new(
        &[
            section(-length * 0.10, [0.045, 0.045], [0.0, -0.004], 2.2),
            section(-length * 0.30, [0.050, 0.055], [side * 0.002, -0.021], 2.1),
            section(-length * 0.62, [0.036, 0.040], [side * 0.001, -0.014], 2.1),
            section(-length * 0.90, [0.027, 0.031], [0.0, -0.002], 2.2),
        ],
        0.014,
        0.010,
    );
    let around = Mesh::contour(&limb.ring(1, PI));
    limb.mesh.with(around)
}

fn along_foot(slices: &[Section], heel_cap: f32, toe_cap: f32) -> Mesh {
    let slices: Vec<Section> = slices
        .iter()
        .map(|slice| Section {
            y: -slice.y,
            ..*slice
        })
        .collect();
    Loft::new(&slices, heel_cap, toe_cap)
        .mesh
        .rotated(Quat::from_rotation_x(-FRAC_PI_2))
}

fn foot(side: f32) -> Mesh {
    let slice = |z: f32, half_width: f32, height: f32, shift: f32| {
        section(
            z,
            [half_width, height / 2.0],
            [side * shift, height / 2.0 - ANKLE_HEIGHT],
            2.8,
        )
    };
    along_foot(
        &[
            slice(-0.045, 0.027, 0.058, 0.0),
            slice(-0.010, 0.032, 0.076, 0.0),
            slice(0.050, 0.037, 0.062, 0.001),
            slice(0.106, 0.0445, 0.034, 0.003),
        ],
        0.014,
        0.010,
    )
}

fn toes(side: f32) -> Mesh {
    const TOE_SHAPES: [[f32; 4]; 5] = [
        [-0.0315, 0.0125, 0.024, 0.066],
        [-0.0105, 0.0085, 0.019, 0.066],
        [0.0065, 0.0080, 0.018, 0.058],
        [0.0225, 0.0077, 0.017, 0.048],
        [0.0375, 0.0073, 0.016, 0.037],
    ];
    let sole = -ANKLE_HEIGHT - TOES.y;
    let slice = |z: f32, x: f32, half_width: f32, height: f32| {
        section(
            z,
            [half_width, height / 2.0],
            [side * x, sole + height / 2.0],
            2.6,
        )
    };
    let hinge = joint(Vec3::new(0.0435, 0.0170, 0.0165));
    let ball = along_foot(
        &[
            slice(0.004, 0.0, 0.0435, 0.034),
            slice(0.018, 0.0, 0.0420, 0.028),
        ],
        0.006,
        0.010,
    );
    TOE_SHAPES
        .into_iter()
        .fold(hinge.with(ball), |mesh, [x, half_width, height, reach]| {
            let nail = Mesh::ellipsoid(
                Vec3::new(side * x, sole + height * 0.93, reach - half_width * 1.05),
                Vec3::new(half_width * 0.62, height * 0.10, half_width * 0.62),
            )
            .surfaced(Surface::Joint);
            let toe = along_foot(
                &[
                    slice(0.012, x, half_width * 0.90, height * 0.95),
                    slice(reach * 0.55, x, half_width * 0.86, height * 0.86),
                    slice(reach - half_width, x, half_width, height),
                ],
                0.006,
                half_width,
            );
            mesh.with(toe).with(nail)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::pose::Pose;
    use crate::core::skeleton::{HEAD_ABOVE_JOINT, HEAD_BELOW_JOINT};

    #[test]
    fn picks_the_part_in_front() {
        let skeleton = Skeleton::default();
        let world = skeleton.world_transforms(&Pose::neutral(&skeleton));
        let parts = build(&Proportions::default());
        let from_front = |point: Vec3| {
            let ray = Ray {
                origin: point + Vec3::Z * 3.0,
                direction: Vec3::NEG_Z,
            };
            pick(&parts, &world, &ray).map(|hit| hit.bone)
        };
        for bone in [Bone::Head, Bone::ForearmLeft, Bone::ShinRight, Bone::Pelvis] {
            let inside = world[bone.index()].transform_point3(Vec3::new(0.0, -0.02, 0.0));
            assert_eq!(from_front(inside), Some(bone));
        }
        assert_eq!(from_front(Vec3::new(1.0, 1.0, 0.0)), None);
    }

    #[test]
    fn every_bone_except_the_root_has_one_part() {
        let parts = build(&Proportions::default());
        for bone in Bone::ALL {
            let count = parts.iter().filter(|part| part.bone == bone).count();
            assert_eq!(count, usize::from(bone != Bone::Root), "{bone:?}");
        }
    }

    #[test]
    fn triangles_face_outward_with_unit_normals() {
        for part in build(&Proportions::default()) {
            let (triangles, rest) = part.mesh.indices.as_chunks::<3>();
            assert!(rest.is_empty());
            for triangle in triangles {
                let [a, b, c] = triangle.map(|index| part.mesh.vertices[index as usize]);
                if a.surface == Surface::Contour {
                    continue;
                }
                let face = (b.position - a.position).cross(c.position - a.position);
                for vertex in [a, b, c] {
                    assert!(vertex.normal.is_normalized(), "{:?}", part.bone);
                    assert!(face.dot(vertex.normal) > 0.0, "{:?} do avesso", part.bone);
                }
            }
        }
    }

    #[test]
    fn neutral_mannequin_stands_on_the_floor_with_human_proportions() {
        let skeleton = Skeleton::default();
        let world = skeleton.world_transforms(&Pose::neutral(&skeleton));
        let (mut lowest, mut highest) = (f32::MAX, f32::MIN);
        let (mut chin, mut left, mut right) = (f32::MAX, f32::MIN, f32::MAX);
        for part in build(&Proportions::default()) {
            let brightest = part
                .mesh
                .vertices
                .iter()
                .filter(|v| v.surface == Surface::Body);
            for vertex in brightest {
                let point = world[part.bone.index()].transform_point3(vertex.position);
                lowest = lowest.min(point.y);
                highest = highest.max(point.y);
                left = left.max(point.x);
                right = right.min(point.x);
                if part.bone == Bone::Head {
                    chin = chin.min(point.y);
                }
            }
        }
        assert!(lowest.abs() < 0.002, "sola em {lowest}");
        assert!((left + right).abs() < 1e-4, "assimétrico: {left} {right}");
        let heads = highest / (highest - chin);
        assert!((7.3..8.0).contains(&heads), "{heads} cabeças");
    }

    #[test]
    fn the_head_mesh_matches_the_measures_used_for_the_height() {
        let head = head();
        let heights = || head.vertices.iter().map(|vertex| vertex.position.y);
        let top = heights().fold(f32::MIN, f32::max);
        let bottom = heights().fold(f32::MAX, f32::min);
        assert!((top - HEAD_ABOVE_JOINT).abs() < 1e-3, "{top}");
        assert!((bottom + HEAD_BELOW_JOINT).abs() < 1e-3, "{bottom}");
    }

    #[test]
    fn parts_stay_connected_at_any_proportion() {
        use crate::core::proportions::{MAX_SCALE, MIN_SCALE};

        for seed in 0..16_u32 {
            let mut proportions = Proportions::default();
            let mut random = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
            for size in proportions.regions_mut() {
                for value in [&mut size.length, &mut size.width] {
                    random ^= random << 13;
                    random ^= random >> 17;
                    random ^= random << 5;
                    *value = if random & 64 == 0 {
                        MIN_SCALE
                    } else {
                        MAX_SCALE
                    };
                }
            }
            let skeleton = Skeleton::new(&proportions);
            let world = skeleton.world_transforms(&Pose::neutral(&skeleton));
            let parts = build(&proportions);
            let placed = |bone: Bone| {
                let mut mesh = parts
                    .iter()
                    .find(|part| part.bone == bone)
                    .unwrap()
                    .mesh
                    .clone();
                for vertex in &mut mesh.vertices {
                    vertex.position = world[bone.index()].transform_point3(vertex.position);
                }
                mesh
            };
            for bone in Bone::ALL {
                let Some(parent) = bone.parent().filter(|parent| *parent != Bone::Root) else {
                    continue;
                };
                let (child_mesh, parent_mesh) = (placed(bone), placed(parent));
                assert!(
                    overlaps(&child_mesh, &parent_mesh) || overlaps(&parent_mesh, &child_mesh),
                    "{bone:?} solto de {parent:?}: {proportions:?}"
                );
            }
        }
    }

    fn overlaps(inner: &Mesh, outer: &Mesh) -> bool {
        let positions = || outer.vertices.iter().map(|vertex| vertex.position);
        let min = positions().fold(Vec3::MAX, Vec3::min);
        let max = positions().fold(Vec3::MIN, Vec3::max);
        inner
            .vertices
            .iter()
            .step_by(3)
            .map(|vertex| vertex.position)
            .filter(|point| point.cmpge(min).all() && point.cmple(max).all())
            .any(|point| is_inside(outer, point))
    }

    fn is_inside(mesh: &Mesh, point: Vec3) -> bool {
        let direction = Vec3::new(0.531, 0.623, 0.574).normalize();
        let mut layers = 0;
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let corners = triangle.map(|index| mesh.vertices[index as usize]);
            if corners[0].surface == Surface::Contour {
                continue;
            }
            let [a, b, c] = corners.map(|corner| corner.position - point);
            let sides = [a.cross(b), b.cross(c), c.cross(a)].map(|side| side.dot(direction));
            let normal = (b - a).cross(c - a);
            let facing = normal.dot(direction);
            let crosses = sides.iter().all(|side| side * facing > 0.0);
            if crosses && a.dot(normal) / facing > 0.0 {
                layers += if facing > 0.0 { 1 } else { -1 };
            }
        }
        layers > 0
    }
}
