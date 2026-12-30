use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::{Quat, Vec2, Vec3};

const SEGMENTS: usize = 48;
const RINGS_PER_SECTION: usize = 8;
const RINGS_PER_CAP: usize = 14;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Body,
    Joint,
    Waist,
    Mark,
    Contour,
    Face,
    EdgeLeft,
    EdgeRight,
    Block,
    Knob,
    Trace,
}

#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub surface: Surface,
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub y: f32,
    pub center: Vec2,
    pub half: Vec2,
    pub squareness: f32,
}

pub fn section(y: f32, half: [f32; 2], center: [f32; 2], squareness: f32) -> Section {
    Section {
        y,
        center: center.into(),
        half: half.into(),
        squareness,
    }
}

impl Section {
    fn point(&self, angle: f32, scale: f32, y: f32) -> Vec3 {
        let (sin, cos) = angle.sin_cos();
        let power = self.squareness;
        let radius = (sin.abs().powf(power) + cos.abs().powf(power)).powf(-1.0 / power);
        let flat = self.center + self.half * Vec2::new(sin, cos) * radius * scale;
        Vec3::new(flat.x, y, flat.y)
    }

    fn interpolate(sections: [Self; 4], t: f32) -> Self {
        let blend = |pick: fn(&Self) -> f32| {
            let [a, b, c, d] = sections.each_ref().map(pick);
            let start = (c - a) / 2.0;
            let end = (d - b) / 2.0;
            let (t2, t3) = (t * t, t * t * t);
            b * (2.0 * t3 - 3.0 * t2 + 1.0)
                + start * (t3 - 2.0 * t2 + t)
                + c * (3.0 * t2 - 2.0 * t3)
                + end * (t3 - t2)
        };
        Self {
            y: blend(|s| s.y),
            center: Vec2::new(blend(|s| s.center.x), blend(|s| s.center.y)),
            half: Vec2::new(blend(|s| s.half.x), blend(|s| s.half.y)),
            squareness: blend(|s| s.squareness),
        }
    }
}

pub struct Loft {
    pub mesh: Mesh,
    rings: usize,
}

impl Loft {
    pub fn new(sections: &[Section], top_cap: f32, bottom_cap: f32) -> Self {
        let (first, last) = (sections[0], sections[sections.len() - 1]);
        let mut rings: Vec<[Vec3; SEGMENTS]> = Vec::new();
        let ring = |section: &Section, scale: f32, y: f32| {
            std::array::from_fn(|i| section.point(TAU * i as f32 / SEGMENTS as f32, scale, y))
        };

        for step in 1..RINGS_PER_CAP {
            let (scale, height) = (FRAC_PI_2 * step as f32 / RINGS_PER_CAP as f32).sin_cos();
            rings.push(ring(&first, scale, first.y + top_cap * height));
        }
        for index in 0..sections.len() - 1 {
            let neighbors = [
                sections[index.saturating_sub(1)],
                sections[index],
                sections[index + 1],
                sections[(index + 2).min(sections.len() - 1)],
            ];
            for step in 0..RINGS_PER_SECTION {
                let t = step as f32 / RINGS_PER_SECTION as f32;
                let section = Section::interpolate(neighbors, t);
                rings.push(ring(&section, 1.0, section.y));
            }
        }
        rings.push(ring(&last, 1.0, last.y));
        for step in (1..RINGS_PER_CAP).rev() {
            let (scale, height) = (FRAC_PI_2 * step as f32 / RINGS_PER_CAP as f32).sin_cos();
            rings.push(ring(&last, scale, last.y - bottom_cap * height));
        }

        let top = Vec3::new(first.center.x, first.y + top_cap, first.center.y);
        let bottom = Vec3::new(last.center.x, last.y - bottom_cap, last.center.y);
        Self {
            mesh: closed_surface(top, &rings, bottom),
            rings: rings.len(),
        }
    }

    pub fn ring(&self, section: usize, half_angle: f32) -> Vec<Vertex> {
        let ring = RINGS_PER_CAP - 1 + section * RINGS_PER_SECTION;
        let reach = (half_angle / TAU * SEGMENTS as f32).round() as i32;
        (-reach..=reach)
            .map(|step| self.vertex(ring, step.rem_euclid(SEGMENTS as i32) as usize))
            .collect()
    }

    pub fn meridian(&self) -> Vec<Vertex> {
        let front = (0..self.rings).rev().map(|ring| self.vertex(ring, 0));
        let back = (0..self.rings).map(|ring| self.vertex(ring, SEGMENTS / 2));
        front.chain([self.mesh.vertices[0]]).chain(back).collect()
    }

    pub fn path(&self, from: Vec2, to: Vec2) -> Vec<Vertex> {
        self.trace(|t| from.lerp(to, t))
    }

    pub fn trace(&self, place: impl Fn(f32) -> Vec2) -> Vec<Vertex> {
        const STEPS: usize = 32;
        (0..=STEPS)
            .map(|step| self.surface(place(step as f32 / STEPS as f32)))
            .collect()
    }

    fn surface(&self, place: Vec2) -> Vertex {
        let ring = (RINGS_PER_CAP - 1) as f32 + place.x * RINGS_PER_SECTION as f32;
        let ring = ring.clamp(0.0, (self.rings - 1) as f32);
        let segment = place.y.rem_euclid(TAU) / TAU * SEGMENTS as f32;
        let blend = |a: Vertex, b: Vertex, t: f32| Vertex {
            position: a.position.lerp(b.position, t),
            normal: a.normal.lerp(b.normal, t).normalize(),
            surface: a.surface,
        };
        let along = |ring: usize| {
            let at = |step: usize| self.vertex(ring, (segment as usize + step) % SEGMENTS);
            blend(at(0), at(1), segment.fract())
        };
        let next = (ring as usize + 1).min(self.rings - 1);
        blend(along(ring as usize), along(next), ring.fract())
    }

    fn vertex(&self, ring: usize, segment: usize) -> Vertex {
        self.mesh.vertices[1 + ring * SEGMENTS + segment]
    }
}

fn closed_surface(top: Vec3, rings: &[[Vec3; SEGMENTS]], bottom: Vec3) -> Mesh {
    let mut positions = vec![top];
    positions.extend(rings.iter().flatten());
    positions.push(bottom);

    let last = positions.len() as u32 - 1;
    let at = |ring: usize, segment: usize| (1 + ring * SEGMENTS + segment % SEGMENTS) as u32;
    let mut indices = Vec::new();
    for segment in 0..SEGMENTS {
        indices.extend([0, at(0, segment), at(0, segment + 1)]);
        for ring in 0..rings.len() - 1 {
            let (a, b) = (at(ring, segment), at(ring, segment + 1));
            let (c, d) = (at(ring + 1, segment), at(ring + 1, segment + 1));
            indices.extend([a, c, b, b, c, d]);
        }
        let end = rings.len() - 1;
        indices.extend([at(end, segment), last, at(end, segment + 1)]);
    }

    let mut normals = vec![Vec3::ZERO; positions.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|index| positions[index as usize]);
        let area_normal = (b - a).cross(c - a);
        for index in triangle {
            normals[*index as usize] += area_normal;
        }
    }
    let vertices = positions
        .into_iter()
        .zip(normals)
        .map(|(position, normal)| Vertex {
            position,
            normal: normal.normalize(),
            surface: Surface::Body,
        })
        .collect();
    Mesh { vertices, indices }
}

impl Mesh {
    pub fn ellipsoid(center: Vec3, radii: Vec3) -> Self {
        const RINGS: usize = 24;
        let rings: Vec<[Vec3; SEGMENTS]> = (1..RINGS)
            .map(|ring| {
                let (radius, y) = (PI * ring as f32 / RINGS as f32).sin_cos();
                std::array::from_fn(|segment| {
                    let (x, z) = (TAU * segment as f32 / SEGMENTS as f32).sin_cos();
                    center + Vec3::new(x * radius, y, z * radius) * radii
                })
            })
            .collect();
        let pole = Vec3::Y * radii.y;
        closed_surface(center + pole, &rings, center - pole)
    }

    pub fn ribbon(path: &[Vertex], half_width: f32, lift: f32) -> Self {
        let mut mesh = Self::default();
        for (index, vertex) in path.iter().enumerate() {
            let previous = path[index.saturating_sub(1)].position;
            let next = path[(index + 1).min(path.len() - 1)].position;
            let side = vertex.normal.cross(next - previous).normalize() * half_width;
            let center = vertex.position + vertex.normal * lift;
            for position in [center - side, center + side] {
                mesh.vertices.push(Vertex {
                    position,
                    ..*vertex
                });
            }
        }
        for step in 0..path.len() as u32 - 1 {
            let [a, b, c, d] = [0, 1, 2, 3].map(|corner| step * 2 + corner);
            mesh.indices.extend([a, c, b, b, c, d]);
        }
        mesh
    }

    pub fn contour(path: &[Vertex]) -> Self {
        let mut mesh = Self::ribbon(path, 0.0008, 0.0006).surfaced(Surface::Contour);
        for pair in mesh.vertices.as_chunks_mut::<2>().0 {
            let side = (pair[1].position - pair[0].position).normalize();
            pair[0].normal = -side;
            pair[1].normal = side;
        }
        mesh
    }

    pub fn trace(path: &[Vertex]) -> Self {
        Self::ribbon(path, 0.0008, 0.0).surfaced(Surface::Trace)
    }

    pub fn only(&self, wanted: impl Fn(Surface) -> bool) -> Self {
        let mut places = vec![None; self.vertices.len()];
        let mut mesh = Self::default();
        for (place, vertex) in places.iter_mut().zip(&self.vertices) {
            if wanted(vertex.surface) {
                *place = Some(mesh.vertices.len() as u32);
                mesh.vertices.push(*vertex);
            }
        }
        for triangle in self.indices.as_chunks::<3>().0 {
            if let [Some(a), Some(b), Some(c)] = triangle.map(|index| places[index as usize]) {
                mesh.indices.extend([a, b, c]);
            }
        }
        mesh
    }

    pub fn facets<const N: usize>(polygons: &[[Vec3; N]]) -> Self {
        let mut mesh = Self::default();
        for polygon in polygons {
            let [a, b, c] = [polygon[0], polygon[1], polygon[2]];
            let normal = (b - a).cross(c - a).normalize();
            let first = mesh.vertices.len() as u32;
            mesh.vertices.extend(polygon.map(|position| Vertex {
                position,
                normal,
                surface: Surface::Face,
            }));
            for corner in 1..N as u32 - 1 {
                mesh.indices
                    .extend([first, first + corner, first + corner + 1]);
            }
        }
        mesh
    }

    pub fn edges(segments: impl IntoIterator<Item = [Vec3; 2]>) -> Self {
        use Surface::{EdgeLeft, EdgeRight};
        let mut mesh = Self::default();
        for [from, to] in segments {
            let Some(along) = (to - from).try_normalize() else {
                continue;
            };
            let first = mesh.vertices.len() as u32;
            let ends = [
                (from, -along, EdgeRight),
                (from, -along, EdgeLeft),
                (to, along, EdgeLeft),
                (to, along, EdgeRight),
            ];
            mesh.vertices
                .extend(ends.map(|(position, normal, surface)| Vertex {
                    position,
                    normal,
                    surface,
                }));
            mesh.indices
                .extend([0, 1, 2, 2, 1, 3].map(|corner| first + corner));
        }
        mesh
    }

    pub fn with(mut self, other: Self) -> Self {
        self.append(other);
        self
    }

    pub fn append(&mut self, other: Self) {
        let offset = self.vertices.len() as u32;
        self.vertices.extend(other.vertices);
        self.indices
            .extend(other.indices.into_iter().map(|index| index + offset));
    }

    pub fn scaled(mut self, scale: Vec3) -> Self {
        for vertex in &mut self.vertices {
            vertex.position *= scale;
            vertex.normal = (vertex.normal / scale).normalize();
        }
        self
    }

    pub fn spanning(self, top: f32, bottom: f32) -> Self {
        let heights = || self.vertices.iter().map(|vertex| vertex.position.y);
        let old_top = heights().fold(f32::MIN, f32::max);
        let old_bottom = heights().fold(f32::MAX, f32::min);
        let stretch = (top - bottom) / (old_top - old_bottom);
        let mut mesh = self.scaled(Vec3::new(1.0, stretch, 1.0));
        for vertex in &mut mesh.vertices {
            vertex.position.y += top - old_top * stretch;
        }
        mesh
    }

    pub fn rotated(mut self, rotation: Quat) -> Self {
        for vertex in &mut self.vertices {
            vertex.position = rotation * vertex.position;
            vertex.normal = rotation * vertex.normal;
        }
        self
    }

    pub fn surfaced(mut self, surface: Surface) -> Self {
        for vertex in &mut self.vertices {
            vertex.surface = surface;
        }
        self
    }
}
