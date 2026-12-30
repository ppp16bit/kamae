use glam::Vec3;

use crate::core::mesh::{Mesh, Surface};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Along {
    X,
    Y,
    Z,
}

pub fn block(form: &Mesh, along: Along, cuts: &[f32], has_middle: bool) -> Mesh {
    let axis = along as usize;
    let (front, right) = ((axis + 1) % 3, (axis + 2) % 3);
    let heights = || form.vertices.iter().map(|vertex| vertex.position[axis]);
    let low = heights().fold(f32::MAX, f32::min);
    let high = heights().fold(f32::MIN, f32::max);

    let last = cuts.len() - 1;
    let slices: Vec<[Vec3; 4]> = cuts
        .iter()
        .enumerate()
        .map(|(index, cut)| {
            let [least, most] = slice(form, axis, low + (high - low) * cut);
            let height = match index {
                0 => low,
                _ if index == last => high,
                _ => low + (high - low) * cut,
            };
            [
                (least[right], most[front]),
                (most[right], most[front]),
                (most[right], least[front]),
                (least[right], least[front]),
            ]
            .map(|(across, ahead)| {
                let mut corner = Vec3::ZERO;
                corner[axis] = height;
                corner[right] = across;
                corner[front] = ahead;
                corner
            })
        })
        .collect();

    let mut faces = vec![slices[last]];
    let [a, b, c, d] = slices[0];
    faces.push([d, c, b, a]);
    let mut edges = Vec::new();
    for ring in &slices {
        edges.extend((0..4).map(|corner| [ring[corner], ring[(corner + 1) % 4]]));
    }
    for pair in slices.windows(2) {
        for corner in 0..4 {
            let next = (corner + 1) % 4;
            faces.push([
                pair[0][corner],
                pair[0][next],
                pair[1][next],
                pair[1][corner],
            ]);
            edges.push([pair[0][corner], pair[1][corner]]);
        }
        if has_middle {
            edges.push([0, 1].map(|end| pair[end][0].midpoint(pair[end][1])));
        }
    }
    Mesh::facets(&faces)
        .surfaced(Surface::Block)
        .with(Mesh::edges(edges))
}

fn slice(form: &Mesh, axis: usize, height: f32) -> [Vec3; 2] {
    let (mut least, mut most) = (Vec3::MAX, Vec3::MIN);
    for triangle in form.indices.as_chunks::<3>().0 {
        let corners = triangle.map(|index| form.vertices[index as usize].position);
        for side in 0..3 {
            let (from, to) = (corners[side], corners[(side + 1) % 3]);
            let (before, after) = (from[axis] - height, to[axis] - height);
            if (before <= 0.0) != (after <= 0.0) {
                let point = from.lerp(to, before / (before - after));
                least = least.min(point);
                most = most.max(point);
            }
        }
    }
    [least, most]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_wraps_the_form_and_faces_outward_along_any_axis() {
        let radii = Vec3::new(0.3, 0.5, 0.4);
        let form = Mesh::ellipsoid(Vec3::new(0.1, 0.2, 0.3), radii);
        for along in [Along::X, Along::Y, Along::Z] {
            let block = block(&form, along, &[0.1, 0.5, 0.9], true);
            let faces = block.indices.as_chunks::<3>().0.iter();
            let faces = faces
                .map(|triangle| triangle.map(|index| block.vertices[index as usize]))
                .filter(|corners| corners[0].surface == Surface::Block);
            let mut count = 0;
            for [a, b, c] in faces {
                let normal = (b.position - a.position).cross(c.position - a.position);
                let outward = a.position + b.position + c.position - Vec3::new(0.3, 0.6, 0.9);
                assert!(normal.dot(outward) > 0.0, "{along:?}");
                assert!(normal.dot(a.normal) > 0.0, "{along:?}");
                count += 1;
            }
            assert_eq!(count, 20);
            let points = || block.vertices.iter().map(|vertex| vertex.position);
            let size = points().fold(Vec3::MIN, Vec3::max) - points().fold(Vec3::MAX, Vec3::min);
            assert!(size.distance(radii * 2.0) < 0.01, "{along:?} {size}");
        }
    }
}
