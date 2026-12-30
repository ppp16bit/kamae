use std::f32::consts::TAU;

use eframe::egui::{Color32, Painter, Pos2, Stroke};
use glam::{Quat, Vec3};

use crate::ui::viewport::Projection;

pub const RING_RADIUS: f32 = 72.0;
const RING_GRAB: f32 = 8.0;
const STEPS: usize = 96;

pub struct Ring {
    pub index: usize,
    pub axis: Vec3,
    center: Vec3,
    pub points: Vec<Vec3>,
}

#[derive(Clone, Copy, Debug)]
pub struct RingGrab {
    pub index: usize,
    pub axis: Vec3,
    pub point: Vec3,
}

pub fn rings_around(
    view: Projection,
    center: Vec3,
    axes: [Option<Vec3>; 3],
    least: f32,
) -> Vec<Ring> {
    let radius = view.world_size(RING_RADIUS, center).max(least);
    let axes = axes.into_iter().enumerate();
    axes.filter_map(|(index, axis)| {
        let axis = axis?.normalize();
        let arm = axis.any_orthonormal_vector() * radius;
        let points = (0..=STEPS).map(|step| {
            let angle = TAU * step as f32 / STEPS as f32;
            center + Quat::from_axis_angle(axis, angle) * arm
        });
        Some(Ring {
            index,
            axis,
            center,
            points: points.collect(),
        })
    })
    .collect()
}

pub fn ring_at(rings: &[Ring], view: Projection, position: Pos2) -> Option<RingGrab> {
    let points = rings
        .iter()
        .flat_map(|ring| ring.points.iter().map(move |point| (ring, *point)));
    let near = points.filter_map(|(ring, point)| {
        let distance = view.position(point)?.distance(position);
        let (index, axis) = (ring.index, ring.axis);
        Some((distance, RingGrab { index, axis, point }))
    });
    let (distance, grab) = near.min_by(|a, b| a.0.total_cmp(&b.0))?;
    (distance < RING_GRAB).then_some(grab)
}

impl Ring {
    pub fn without(mut self, view: Projection, is_covered: impl Fn(Pos2) -> bool) -> Self {
        for point in &mut self.points {
            if view.position(*point).is_none_or(&is_covered) {
                *point = Vec3::NAN;
            }
        }
        self
    }

    pub fn paint(&self, painter: &Painter, view: Projection, color: Color32, is_engaged: bool) {
        let forward = view.camera.forward();
        let width = if is_engaged { 4.0 } else { 2.0 };
        let pairs = self.points.windows(2);
        for pair in pairs.filter(|pair| pair.iter().all(|point| point.is_finite())) {
            let (Some(from), Some(to)) = (view.position(pair[0]), view.position(pair[1])) else {
                continue;
            };
            let is_behind = (pair[0] - self.center).dot(forward) > 1e-4;
            let color = if is_behind {
                color.gamma_multiply(0.3)
            } else {
                color
            };
            painter.line_segment([from, to], Stroke::new(width, color));
        }
    }
}
