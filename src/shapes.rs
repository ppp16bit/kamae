use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use crate::core::collide::extremes;
use crate::core::mesh::{Mesh, Surface, Vertex};
use crate::core::picking::Ray;
use crate::core::prop::{Prop, Shape};

const SEGMENTS: usize = 64;
const TUBE_SEGMENTS: usize = 24;
const RING_TUBE: f32 = 0.1;
const RING_PIECES: usize = 16;
const OUTLINE: usize = 200;

struct Solid {
    mesh: Mesh,
    edges: Vec<[Vec3; 2]>,
}

pub struct Model {
    pub mesh: Mesh,
    pub half: Vec3,
    pub radius: f32,
    pub pieces: Vec<Vec<Vec3>>,
    shape: Shape,
    scale: Vec3,
}

impl Model {
    pub fn new(prop: &Prop) -> Self {
        let Solid { mesh, edges } = solid(prop.shape);
        let scale = prop.scale();
        let mesh = mesh.scaled(scale);
        let positions = || mesh.vertices.iter().map(|vertex| vertex.position);
        let half = positions().fold(Vec3::ZERO, |half, point| half.max(point.abs()));
        let radius = positions().map(Vec3::length).fold(0.0, f32::max);
        let pieces = pieces(prop.shape, &mesh);
        let edges = edges.iter().map(|ends| ends.map(|point| point * scale));
        Self {
            mesh: mesh.with(Mesh::edges(edges)),
            half,
            radius,
            pieces,
            shape: prop.shape,
            scale,
        }
    }

    pub fn fits(&self, prop: &Prop) -> bool {
        self.shape == prop.shape && self.scale == prop.scale()
    }

    pub fn lowest(&self, prop: &Prop) -> f32 {
        let stretch = prop.scale() / self.scale;
        let place = prop.place();
        let heights = self.mesh.vertices.iter().map(|vertex| {
            let point = place.transform_point3(vertex.position * stretch);
            point.y
        });
        heights.fold(f32::MAX, f32::min)
    }

    pub fn points(&self, prop: &Prop) -> impl Iterator<Item = Vec3> {
        let place = prop.place();
        let vertices = self.mesh.vertices.iter();
        vertices.map(move |vertex| place.transform_point3(vertex.position))
    }

    pub fn pick(&self, prop: &Prop, ray: &Ray) -> Option<Vec3> {
        if ray.distance(prop.position) > self.radius {
            return None;
        }
        let local = ray.transformed(&prop.place().inverse());
        local.hit_mesh(&self.mesh).map(|distance| ray.at(distance))
    }
}

fn pieces(shape: Shape, mesh: &Mesh) -> Vec<Vec<Vec3>> {
    let vertices = mesh.vertices.iter();
    let points: Vec<Vec3> = vertices.map(|vertex| vertex.position).collect();
    if shape != Shape::Ring {
        return vec![extremes(&points, OUTLINE)];
    }
    let row = TUBE_SEGMENTS + 1;
    let step = SEGMENTS / RING_PIECES;
    (0..RING_PIECES)
        .map(|piece| {
            let first = piece * step;
            let ends = [first, first + step / 2, first + step];
            let slices = ends.map(|turn| &points[turn * row..(turn + 1) * row]);
            slices.concat()
        })
        .collect()
}

fn solid(shape: Shape) -> Solid {
    match shape {
        Shape::Box => block(),
        Shape::Sphere => Solid {
            mesh: Mesh::ellipsoid(Vec3::ZERO, Vec3::splat(0.5)),
            edges: Vec::new(),
        },
        Shape::Cylinder => round(1.0),
        Shape::Cone => round(0.0),
        Shape::Pyramid => pyramid(),
        Shape::Ramp => ramp(),
        Shape::Ring => ring(),
    }
}

fn corner(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z) * 0.5
}

fn loop_of<const N: usize>(points: [Vec3; N]) -> impl Iterator<Item = [Vec3; 2]> {
    (0..N).map(move |index| [points[index], points[(index + 1) % N]])
}

fn square(y: f32) -> [Vec3; 4] {
    [(-1.0, 1.0), (1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)].map(|(x, z)| corner(x, y, z))
}

fn block() -> Solid {
    let (low, high) = (square(-1.0), square(1.0));
    let mut faces = vec![high, [low[3], low[2], low[1], low[0]]];
    faces.extend((0..4).map(|side| {
        let next = (side + 1) % 4;
        [low[side], low[next], high[next], high[side]]
    }));
    let posts = (0..4).map(|side| [low[side], high[side]]);
    Solid {
        mesh: Mesh::facets(&faces),
        edges: loop_of(low).chain(loop_of(high)).chain(posts).collect(),
    }
}

fn pyramid() -> Solid {
    let (low, top) = (square(-1.0), corner(0.0, 1.0, 0.0));
    let sides: Vec<[Vec3; 3]> = loop_of(low).map(|[from, to]| [from, to, top]).collect();
    Solid {
        mesh: Mesh::facets(&sides).with(Mesh::facets(&[[low[3], low[2], low[1], low[0]]])),
        edges: loop_of(low)
            .chain(low.map(|corner| [corner, top]))
            .collect(),
    }
}

fn ramp() -> Solid {
    let low = square(-1.0);
    let [left, right] = [corner(-1.0, 1.0, -1.0), corner(1.0, 1.0, -1.0)];
    let faces = [
        [low[0], low[1], right, left],
        [low[2], low[3], left, right],
        [low[3], low[2], low[1], low[0]],
    ];
    let sides = [[low[1], low[2], right], [low[3], low[0], left]];
    let slopes = [
        [left, right],
        [low[0], left],
        [low[1], right],
        [low[2], right],
        [low[3], left],
    ];
    Solid {
        mesh: Mesh::facets(&faces).with(Mesh::facets(&sides)),
        edges: loop_of(low).chain(slopes).collect(),
    }
}

fn round(top: f32) -> Solid {
    let around = |step: usize| {
        let (x, z) = (TAU * step as f32 / SEGMENTS as f32).sin_cos();
        Vec3::new(x, 0.0, z)
    };
    let mut mesh = Mesh::default();
    let mut edges = Vec::new();
    for step in 0..=SEGMENTS {
        let out = around(step);
        let normal = (out + Vec3::Y * (1.0 - top) / 2.0).normalize();
        for (y, radius) in [(-0.5, 0.5), (0.5, 0.5 * top)] {
            mesh.vertices.push(Vertex {
                position: out * radius + Vec3::Y * y,
                normal,
                surface: Surface::Body,
            });
        }
    }
    for step in 0..SEGMENTS as u32 {
        let first = step * 2;
        mesh.indices.extend([first, first + 2, first + 1]);
        if top > 0.0 {
            mesh.indices.extend([first + 1, first + 2, first + 3]);
        }
    }
    let mut caps = Vec::new();
    for step in 0..SEGMENTS {
        let ends = [around(step) * 0.5, around(step + 1) * 0.5];
        let [low, high] = [-0.5, 0.5].map(|y| ends.map(|end| end + Vec3::Y * y));
        caps.push([low[1], low[0], Vec3::Y * -0.5]);
        edges.push(low);
        if top > 0.0 {
            caps.push([high[0], high[1], Vec3::Y * 0.5]);
            edges.push(high);
        }
    }
    Solid {
        mesh: mesh.with(Mesh::facets(&caps)),
        edges,
    }
}

fn ring() -> Solid {
    let mut mesh = Mesh::default();
    for turn in 0..=SEGMENTS {
        let (x, z) = (TAU * turn as f32 / SEGMENTS as f32).sin_cos();
        for step in 0..=TUBE_SEGMENTS {
            let tube = Vec2::from_angle(TAU * step as f32 / TUBE_SEGMENTS as f32);
            let out = 0.5 - RING_TUBE + RING_TUBE * tube.x;
            mesh.vertices.push(Vertex {
                position: Vec3::new(x * out, tube.y / 2.0, z * out),
                normal: Vec3::new(x * tube.x / RING_TUBE, tube.y * 2.0, z * tube.x / RING_TUBE)
                    .normalize(),
                surface: Surface::Body,
            });
        }
    }
    let row = TUBE_SEGMENTS as u32 + 1;
    for turn in 0..SEGMENTS as u32 {
        for step in 0..TUBE_SEGMENTS as u32 {
            let first = turn * row + step;
            let next = first + row;
            mesh.indices
                .extend([first, next, first + 1, first + 1, next, next + 1]);
        }
    }
    Solid {
        mesh,
        edges: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use glam::Quat;

    use super::*;

    fn volume(mesh: &Mesh) -> f32 {
        let corners =
            |triangle: &[u32; 3]| triangle.map(|index| mesh.vertices[index as usize].position);
        let triangles = mesh.indices.as_chunks::<3>().0.iter().map(corners);
        triangles.map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    #[test]
    fn every_shape_is_closed_faces_outward_and_fills_its_size() {
        let tube = PI * RING_TUBE * 0.5 * TAU * (0.5 - RING_TUBE);
        let expected = [
            (Shape::Box, 1.0),
            (Shape::Sphere, PI / 6.0),
            (Shape::Cylinder, PI / 4.0),
            (Shape::Cone, PI / 12.0),
            (Shape::Pyramid, 1.0 / 3.0),
            (Shape::Ramp, 0.5),
            (Shape::Ring, tube),
        ];
        for (shape, share) in expected {
            let mut prop = Prop::new(shape);
            prop.size = Vec3::new(0.3, 0.7, 1.1);
            let model = Model::new(&prop);
            let filled = volume(&model.mesh) / prop.size.element_product();
            assert!((filled / share - 1.0).abs() < 0.02, "{shape:?}: {filled}");
            assert!((model.half * 2.0 - prop.size).length() < 0.01, "{shape:?}");
            for triangle in model.mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = triangle.map(|index| model.mesh.vertices[index as usize]);
                let face = (b.position - a.position).cross(c.position - a.position);
                if a.surface != Surface::EdgeRight && face.length() > 1e-9 {
                    assert!(face.dot(a.normal + b.normal + c.normal) > 0.0, "{shape:?}");
                }
            }
        }
    }

    #[test]
    fn picking_and_the_lowest_point_follow_the_rotation() {
        let mut prop = Prop::new(Shape::Box);
        prop.position = Vec3::new(0.5, 1.0, 0.0);
        prop.rotation = Quat::from_rotation_z(PI / 4.0);
        let model = Model::new(&prop);
        let half_diagonal = 0.2 * 2.0_f32.sqrt();
        assert!((model.lowest(&prop) - (1.0 - half_diagonal)).abs() < 1e-4);
        let from_front = |x: f32| {
            let ray = Ray {
                origin: Vec3::new(x, 1.0, 5.0),
                direction: Vec3::NEG_Z,
            };
            model.pick(&prop, &ray)
        };
        let point = from_front(0.5 + half_diagonal - 0.01).unwrap();
        assert!((point.z - 0.2).abs() < 1e-4);
        assert!(from_front(0.5 + half_diagonal + 0.01).is_none());
        prop.size.y *= 2.0;
        assert!(!model.fits(&prop));
        assert!(model.lowest(&prop) < 1.0 - half_diagonal);
    }
}
