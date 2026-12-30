use glam::{Affine3A, Vec3};

use crate::core::mesh::Mesh;

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    pub fn transformed(&self, transform: &Affine3A) -> Self {
        Self {
            origin: transform.transform_point3(self.origin),
            direction: transform.transform_vector3(self.direction),
        }
    }

    pub fn closest_point(&self, point: Vec3) -> Vec3 {
        self.at((point - self.origin).dot(self.direction).max(0.0))
    }

    pub fn distance(&self, point: Vec3) -> f32 {
        self.closest_point(point).distance(point)
    }

    pub fn hit_plane(&self, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let slope = self.direction.dot(normal);
        if slope.abs() < 1e-4 {
            return None;
        }
        let distance = (point - self.origin).dot(normal) / slope;
        (distance > 0.0).then(|| self.at(distance))
    }

    pub fn nearest_along(&self, point: Vec3, direction: Vec3) -> Option<f32> {
        let away = point - self.origin;
        let slope = self.direction.dot(direction);
        let apart = 1.0 - slope * slope;
        (apart > 1e-3).then(|| (slope * away.dot(self.direction) - away.dot(direction)) / apart)
    }

    pub fn hit_sphere(&self, center: Vec3, radius: f32) -> Option<[Vec3; 2]> {
        let middle = (center - self.origin).dot(self.direction);
        let gap = radius * radius - self.at(middle).distance_squared(center);
        (gap >= 0.0).then(|| [self.at(middle - gap.sqrt()), self.at(middle + gap.sqrt())])
    }

    pub fn hit_mesh(&self, mesh: &Mesh) -> Option<f32> {
        let mut nearest: Option<f32> = None;
        for triangle in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|index| mesh.vertices[index as usize].position);
            if let Some(distance) = self.hit_triangle(a, b, c)
                && nearest.is_none_or(|nearest| distance < nearest)
            {
                nearest = Some(distance);
            }
        }
        nearest
    }

    fn hit_triangle(&self, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
        let (ab, ac) = (b - a, c - a);
        let p = self.direction.cross(ac);
        let determinant = ab.dot(p);
        if determinant <= 0.0 {
            return None;
        }
        let from_a = self.origin - a;
        let u = from_a.dot(p);
        let q = from_a.cross(ab);
        let v = self.direction.dot(q);
        if u < 0.0 || v < 0.0 || u + v > determinant {
            return None;
        }
        let distance = ac.dot(q) / determinant;
        (distance > 0.0).then_some(distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hits_the_nearest_front_face() {
        let mesh = Mesh::ellipsoid(Vec3::ZERO, Vec3::splat(0.5));
        let ray = Ray {
            origin: Vec3::new(0.01, 0.02, 3.0),
            direction: Vec3::NEG_Z,
        };
        let distance = ray.hit_mesh(&mesh).unwrap();
        assert!((distance - 2.5).abs() < 0.01, "{distance}");

        let miss = Ray {
            origin: Vec3::new(0.6, 0.0, 3.0),
            ..ray
        };
        assert!(miss.hit_mesh(&mesh).is_none());
        assert!(miss.hit_sphere(Vec3::ZERO, 0.5).is_none());
    }
}
