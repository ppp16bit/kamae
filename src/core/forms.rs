use glam::{Vec2, Vec3};

use crate::core::skeleton::Bone;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub bone: Bone,
    pub ends: [Vec3; 2],
    pub normal: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forms {
    pub outline: Vec<Vec<Vec3>>,
    pub traces: Vec<Trace>,
}

pub fn hull(points: &[Vec2]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (points[*a], points[*b]);
        a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
    });
    let half = |order: &mut dyn Iterator<Item = usize>| {
        let mut chain: Vec<usize> = Vec::new();
        for index in order {
            while let [.., a, b] = chain[..] {
                let turn = (points[b] - points[a]).perp_dot(points[index] - points[a]);
                if turn > 0.0 {
                    break;
                }
                chain.pop();
            }
            chain.push(index);
        }
        chain.pop();
        chain
    };
    let mut around = half(&mut order.iter().copied());
    around.extend(half(&mut order.iter().rev().copied()));
    around
}

pub fn smooth_loop(corners: &[Vec3], steps: usize) -> Vec<Vec3> {
    let count = corners.len();
    let at = |index: usize| corners[index % count];
    (0..count)
        .flat_map(|index| {
            let [before, from, to, after] = [count - 1, 0, 1, 2].map(|step| at(index + step));
            (0..steps).map(move |step| {
                let t = step as f32 / steps as f32;
                let (t2, t3) = (t * t, t * t * t);
                let reach = from.distance(to);
                let lean = |a: Vec3, b: Vec3| (b - a).normalize_or_zero() * reach;
                from * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + lean(before, to) * (t3 - 2.0 * t2 + t)
                    + to * (3.0 * t2 - 2.0 * t3)
                    + lean(from, after) * (t3 - t2)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hull_keeps_only_the_outer_points_in_order() {
        let square = [
            Vec2::new(0.0, 0.0),
            Vec2::new(0.5, 0.4),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.3, 0.6),
            Vec2::new(0.0, 1.0),
        ];
        assert_eq!(hull(&square), [0, 3, 2, 5]);
        assert!(hull(&[]).is_empty());
        assert!(hull(&[Vec2::ONE; 4]).len() < 3);
    }

    #[test]
    fn a_smoothed_loop_passes_through_its_corners_and_rounds_them() {
        let corners: Vec<Vec3> = (0..8)
            .map(|step| (std::f32::consts::TAU * step as f32 / 8.0).sin_cos())
            .map(|(sin, cos)| Vec3::new(cos, sin, 0.0))
            .collect();
        let smooth = smooth_loop(&corners, 4);
        assert_eq!(smooth.len(), 32);
        for (index, corner) in corners.iter().enumerate() {
            assert!(smooth[index * 4].distance(*corner) < 1e-6);
        }
        assert!(smooth.iter().all(|p| (p.length() - 1.0).abs() < 0.02));
    }
}
