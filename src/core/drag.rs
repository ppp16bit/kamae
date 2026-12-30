use glam::{Quat, Vec3};

use crate::core::picking::Ray;

const EDGE_ON: f32 = 0.3;

#[derive(Debug)]
pub struct ScreenPlane {
    pub point: Vec3,
    pub view: Vec3,
    pub offset: Vec3,
}

impl ScreenPlane {
    pub fn target(&self, ray: &Ray) -> Option<Vec3> {
        ray.hit_plane(self.point, self.view)
            .map(|point| point + self.offset)
    }
}

#[derive(Debug)]
pub struct Spin {
    pub axis: Vec3,
    pub angle: f32,
    center: Vec3,
    path: Path,
}

#[derive(Debug)]
enum Path {
    Around {
        last: Vec3,
    },
    Along {
        from: Vec3,
        view: Vec3,
        per_angle: Vec3,
    },
}

impl Spin {
    pub fn new(axis: Vec3, center: Vec3, grabbed: Vec3, view: Vec3) -> Self {
        let arm = (grabbed - center).reject_from(axis);
        let path = if axis.dot(view).abs() > EDGE_ON {
            Path::Around {
                last: arm.normalize_or(axis.any_orthonormal_vector()),
            }
        } else {
            let tangent = axis.cross(arm);
            Path::Along {
                from: grabbed,
                view,
                per_angle: tangent.reject_from(view).normalize_or_zero() / arm.length().max(1e-4),
            }
        };
        Self {
            axis,
            angle: 0.0,
            center,
            path,
        }
    }

    pub fn goes_around(&self) -> bool {
        matches!(self.path, Path::Around { .. })
    }

    pub fn rotation(&self) -> Quat {
        Quat::from_axis_angle(self.axis, self.angle)
    }

    pub fn follow(&mut self, ray: &Ray) -> bool {
        match &mut self.path {
            Path::Around { last } => {
                let Some(point) = ray.hit_plane(self.center, self.axis) else {
                    return false;
                };
                let Some(arm) = (point - self.center).try_normalize() else {
                    return false;
                };
                self.angle += last.cross(arm).dot(self.axis).atan2(last.dot(arm));
                *last = arm;
            }
            Path::Along {
                from,
                view,
                per_angle,
            } => {
                let Some(point) = ray.hit_plane(*from, *view) else {
                    return false;
                };
                self.angle = (point - *from).dot(*per_angle);
            }
        }
        true
    }
}
