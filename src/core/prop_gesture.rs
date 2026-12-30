use glam::Vec3;

use crate::core::drag::{ScreenPlane, Spin};
use crate::core::picking::Ray;
use crate::core::prop::{FARTHEST, Prop, limited_size};

#[derive(Debug)]
pub struct PropGesture {
    kind: Kind,
    start: Prop,
}

#[derive(Debug)]
enum Kind {
    Move { from_hand: Vec3, plane: ScreenPlane },
    Slide { from_hand: Vec3 },
    Turn(Spin),
    Stretch(Stretch),
}

#[derive(Debug)]
struct Stretch {
    axis: usize,
    direction: Vec3,
    extent: Vec3,
    grabbed: Option<f32>,
    keep_ratio: bool,
}

impl PropGesture {
    pub fn drag(prop: &Prop, grabbed: Vec3, view: Vec3) -> Self {
        let plane = ScreenPlane {
            point: grabbed,
            view,
            offset: Vec3::ZERO,
        };
        let from_hand = prop.position - grabbed;
        Self::new(prop, Kind::Move { from_hand, plane })
    }

    pub fn slide(prop: &Prop, grabbed: Vec3) -> Self {
        let from_hand = prop.position - grabbed;
        Self::new(prop, Kind::Slide { from_hand })
    }

    pub fn turn(prop: &Prop, axis: Vec3, grabbed: Vec3, view: Vec3) -> Self {
        let spin = Spin::new(axis, prop.position, grabbed, view);
        Self::new(prop, Kind::Turn(spin))
    }

    pub fn stretch(prop: &Prop, axis: usize, extent: Vec3, keep_ratio: bool) -> Self {
        let stretch = Stretch {
            axis,
            direction: prop.direction(axis),
            extent,
            grabbed: None,
            keep_ratio,
        };
        Self::new(prop, Kind::Stretch(stretch))
    }

    fn new(prop: &Prop, kind: Kind) -> Self {
        Self {
            kind,
            start: prop.clone(),
        }
    }

    pub fn push(&mut self, distance: f32) {
        if let Kind::Move { plane, .. } = &mut self.kind {
            plane.offset += plane.view * distance;
        }
    }

    pub fn update(&mut self, prop: &mut Prop, ray: &Ray, lowest: Option<&dyn Fn(&Prop) -> f32>) {
        let start = &self.start;
        match &mut self.kind {
            Kind::Move { from_hand, plane } => {
                if let Some(target) = plane.target(ray) {
                    prop.position = (target + *from_hand).clamp_length_max(FARTHEST);
                }
            }
            Kind::Slide { from_hand } => {
                if let Some(point) = ray.hit_plane(Vec3::ZERO, Vec3::Y) {
                    let place = (point + *from_hand).with_y(0.0).clamp_length_max(FARTHEST);
                    prop.position = place.with_y(start.position.y);
                }
            }
            Kind::Turn(spin) => {
                if spin.follow(ray) {
                    prop.rotation = (spin.rotation() * start.rotation).normalize();
                    prop.position = start.position;
                }
            }
            Kind::Stretch(stretch) => stretch.update(start, prop, ray),
        }
        if let Some(lowest) = lowest {
            prop.position.y += (-lowest(prop)).max(0.0);
        }
    }
}

impl Stretch {
    fn update(&mut self, start: &Prop, prop: &mut Prop, ray: &Ray) {
        let Some(reached) = ray.nearest_along(start.position, self.direction) else {
            return;
        };
        let grown = reached - *self.grabbed.get_or_insert(reached);
        let size = start.size[self.axis];
        let wanted = size * (1.0 + grown / self.extent[self.axis]);
        let size = if self.keep_ratio {
            start.size * (wanted / size).max(0.0)
        } else {
            let mut size = start.size;
            size[self.axis] = wanted;
            size
        };
        *prop = resized(start, size, self.extent, self.axis);
    }
}

pub fn resized(prop: &Prop, size: Vec3, extent: Vec3, held: usize) -> Prop {
    let size = limited_size(size);
    let grown = extent[held] * (size[held] / prop.size[held] - 1.0);
    Prop {
        size,
        position: prop.position + prop.direction(held) * grown / 2.0,
        ..prop.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use glam::Quat;

    use super::*;
    use crate::core::prop::{LEAST_SIZE, Shape};

    fn ray(x: f32, y: f32) -> Ray {
        Ray {
            origin: Vec3::new(x, y, 3.0),
            direction: Vec3::NEG_Z,
        }
    }

    fn lowest(prop: &Prop) -> f32 {
        let corners = (0..8).map(|corner| {
            let side = |bit: u32| if corner >> bit & 1 == 0 { -0.5 } else { 0.5 };
            let corner = Vec3::new(side(0), side(1), side(2)) * prop.size;
            prop.place().transform_point3(corner).y
        });
        corners.fold(f32::MAX, f32::min)
    }

    #[test]
    fn a_dragged_prop_follows_the_cursor_and_stops_at_the_floor() {
        let mut prop = Prop::new(Shape::Box);
        let grabbed = Vec3::new(0.1, 0.3, 0.2);
        let mut gesture = PropGesture::drag(&prop, grabbed, Vec3::NEG_Z);
        gesture.push(0.5);
        gesture.update(&mut prop, &ray(0.4, 0.8), Some(&lowest));
        assert!(prop.position.distance(Vec3::new(0.3, 0.7, -0.5)) < 1e-5);
        gesture.update(&mut prop, &ray(0.4, -2.0), Some(&lowest));
        assert!(lowest(&prop).abs() < 1e-5);
        gesture.update(&mut prop, &ray(0.4, -2.0), None);
        assert!(prop.position.y < -1.0);
    }

    #[test]
    fn stretching_moves_one_face_and_keeps_the_opposite_one() {
        for rotation in [Quat::IDENTITY, Quat::from_rotation_z(FRAC_PI_2)] {
            let mut prop = Prop::new(Shape::Box);
            prop.rotation = rotation;
            let start = prop.clone();
            let up = prop.direction(1);
            let face = |prop: &Prop, side: f32| prop.position + up * side * prop.size.y / 2.0;
            let mut gesture = PropGesture::stretch(&prop, 1, prop.size, false);
            let from = face(&start, 1.0) + up * 0.05;
            gesture.update(&mut prop, &ray(from.x, from.y), None);
            assert_eq!(prop, start);
            let to = from + up * 0.3;
            gesture.update(&mut prop, &ray(to.x, to.y), None);
            assert!((prop.size - Vec3::new(0.4, 0.7, 0.4)).length() < 1e-4);
            assert!(face(&prop, -1.0).distance(face(&start, -1.0)) < 1e-4);
            let below = from - up * 3.0;
            gesture.update(&mut prop, &ray(below.x, below.y), None);
            assert_eq!(prop.size.y, LEAST_SIZE);
            assert!(face(&prop, -1.0).distance(face(&start, -1.0)) < 1e-4);
        }
    }

    #[test]
    fn keeping_the_ratio_scales_every_side() {
        let mut prop = Prop::new(Shape::Ramp);
        let start = prop.clone();
        let mut gesture = PropGesture::stretch(&prop, 0, prop.size, true);
        gesture.update(&mut prop, &ray(0.25, 0.1), None);
        gesture.update(&mut prop, &ray(0.75, 0.1), None);
        assert!((prop.size - start.size * 2.0).length() < 1e-4);
    }

    #[test]
    fn turning_on_the_floor_never_sinks_a_corner() {
        let mut prop = Prop::new(Shape::Box);
        let center = prop.position;
        let mut gesture = PropGesture::turn(&prop, Vec3::Z, center + Vec3::X * 0.3, Vec3::NEG_Z);
        let side = std::f32::consts::FRAC_1_SQRT_2 * 0.3;
        gesture.update(&mut prop, &ray(side, center.y + side), Some(&lowest));
        let turn = Quat::from_rotation_z(FRAC_PI_2 / 2.0);
        assert!(prop.rotation.angle_between(turn) < 1e-3);
        assert!(lowest(&prop).abs() < 1e-5);
        assert!(prop.position.y > center.y + 0.05);
    }
}
