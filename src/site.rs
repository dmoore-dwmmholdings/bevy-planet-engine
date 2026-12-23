//! Stable coordinates for selection, unit placement and orders.
use crate::{Body, BodyKind, CelestialBody, SurfaceSampler};
use bevy::prelude::*;

/// An intersection with a body's reference sphere. Sort hits by distance for picking.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapHit {
    /// Distance along the original ray in world units.
    pub distance: f32,
    /// Unit direction in the body's rotating coordinate frame.
    pub direction: Dir3,
}

/// A terrain sample in units of the nominal body radius.
///
/// Store the owning entity and direction in an order. Resample after changing
/// terrain. A child transform computed with [`Self::local_position`] follows
/// the body without resampling when the planet rotates or moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSite {
    /// Direction from the center in body space.
    pub direction: Dir3,
    /// Signed bed elevation. Negative values on a moon are dry depressions.
    pub elevation: f32,
    /// Depth below mean water level, zero on dry ground and moons.
    pub depth: f32,
}

impl SurfaceSite {
    /// Radial distance to land or mean water level, in nominal radii.
    pub fn radius(self) -> f32 {
        1.0 + (self.elevation + self.depth)
    }

    /// Translation for a child of the body root. Both arguments use game units.
    pub fn local_position(self, radius: f32, clearance: f32) -> Vec3 {
        *self.direction * (radius * self.radius() + clearance)
    }

    /// Shortest reference-sphere arc length to a destination on this body.
    /// This ignores obstacles and relief. Interpolate directions with [`Dir3::slerp`].
    pub fn arc_distance(self, destination: Dir3, radius: f32) -> f32 {
        radius * self.direction.angle_between(*destination)
    }
}

impl CelestialBody {
    /// Build a CPU terrain cache for this body, or return `None` for a star.
    /// Reuse the result across units and ticks until the terrain recipe changes.
    pub fn sampler(&self) -> Option<SurfaceSampler> {
        match self.kind {
            BodyKind::Planet(w) => Some(w.sampler(Body::Planet)),
            BodyKind::Moon(w) => Some(w.sampler(Body::Moon)),
            BodyKind::Sun(_) => None,
        }
    }

    /// Project a world ray onto the nominal sphere for strategic map orders.
    ///
    /// Returns the nearest forward crossing, including the exit for an interior
    /// origin. Handles parent transforms and uniform scale. A singular transform
    /// or a miss returns `None`. Mountains and waves do not affect the hit.
    /// For close terrain interactions, raycast the displaced mesh instead.
    pub fn map_hit(&self, pose: &GlobalTransform, ray: Ray3d) -> Option<MapHit> {
        let frame = pose.affine();
        if frame.matrix3.determinant() == 0. {
            return None;
        }
        let inverse = frame.inverse();
        let eye = inverse.transform_point3(ray.origin);
        let velocity = inverse.transform_vector3(*ray.direction);
        let (dir, speed) = Dir3::new_and_length(velocity).ok()?;
        let along = -eye.dot(*dir);
        // Perpendicular distance avoids subtracting two squared orbital distances.
        let closest = eye + along * *dir;
        let half = (self.radius * self.radius - closest.length_squared()).sqrt();
        let offset = if along >= half { -half } else { half };
        let distance = (along + offset) / speed;
        if !distance.is_finite() || distance < 0. {
            return None;
        }
        Some(MapHit {
            distance,
            direction: Dir3::new(closest + offset * *dir).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_in_body_space_and_follows_rotation() {
        let body = CelestialBody::planet(42, 2., 1.);
        let center = Vec3::new(4., 2., -3.);
        let pose = GlobalTransform::from(
            Transform::from_translation(center)
                .with_scale(Vec3::splat(3.))
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)),
        );
        let ray = Ray3d::new(center + Vec3::Z * 11., Dir3::NEG_Z);
        let hit = body.map_hit(&pose, ray).unwrap();
        assert!((hit.distance - 5.).abs() < 1e-5);
        assert!(hit.direction.distance(Vec3::NEG_X) < 1e-5);
        let site = body.sampler().unwrap().site(hit.direction);
        let pos = pose.transform_point(site.local_position(body.radius, 0.1));
        assert!(pos.distance(center + Vec3::Z * (6. * site.radius() + 0.3)) < 1e-5);
        assert!((site.arc_distance(Dir3::Y, 2.) - std::f32::consts::PI).abs() < 1e-5);
    }

    #[test]
    fn rejects_misses_and_picks_exit_from_inside() {
        let body = CelestialBody::sun(1, 1., 10.);
        assert!(body.sampler().is_none());
        let hit = |eye| body.map_hit(&GlobalTransform::IDENTITY, Ray3d::new(eye, Dir3::X));
        assert!(hit(Vec3::Y * 2.).is_none());
        assert!(hit(Vec3::X * 2.).is_none());
        assert_eq!(hit(Vec3::ZERO).unwrap().distance, 1.);
        assert_eq!(hit(Vec3::Y - Vec3::X).unwrap().distance, 1.);
    }

    #[test]
    fn submerged_bed_and_dry_craters_are_distinct() {
        let planet = CelestialBody::planet(42, 1., 1.).sampler().unwrap();
        let moon = CelestialBody::moon(42, 1., 1.).sampler().unwrap();
        let mut found = [false; 3];
        for i in 0..256 {
            let a = i as f32 * 0.11;
            let dir = Dir3::new(Vec3::new(a.cos(), (a * 3.).sin(), a.sin())).unwrap();
            let land = planet.site(dir);
            let crater = moon.site(dir);
            assert_eq!(land.radius(), 1. + land.elevation.max(0.));
            assert_eq!(crater.depth, 0.);
            assert_eq!(crater.radius(), 1. + crater.elevation);
            found[0] |= land.depth > 0.;
            found[1] |= land.elevation > 0.;
            found[2] |= crater.elevation < 0.;
        }
        assert!(found.into_iter().all(|seen| seen));
    }
}
