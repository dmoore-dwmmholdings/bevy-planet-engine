//! Picking and sampling locations on a rotating body.
use crate::{Body, BodyKind, CelestialBody, SurfaceSampler};
use bevy::prelude::*;

/// Where a ray crosses the reference sphere. If several bodies overlap in the
/// view, the nearest crossing has the smallest [`Self::distance`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapHit {
    /// Distance along the original ray in world units.
    pub distance: f32,
    /// Unit direction in the body's rotating coordinate frame.
    pub direction: Dir3,
}

/// A terrain sample in units of the nominal body radius.
///
/// For a marker that stays on the same hill as the planet turns, make it
/// a child of the planet and set its translation with [`Self::local_position`].
/// If the terrain changes, sample the same direction again to find the new height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceSite {
    /// Direction from the center in body space.
    pub direction: Dir3,
    /// Signed bed elevation. Negative values on a moon are dry depressions.
    pub elevation: f32,
    /// Depth below the local river or lake surface, or mean sea level. Zero on dry ground and moons.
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

    /// Distance along the shortest arc between two directions on a sphere.
    /// The result uses the same units as `radius` and ignores elevation changes.
    /// Interpolate along the arc with [`Dir3::slerp`].
    pub fn arc_distance(self, destination: Dir3, radius: f32) -> f32 {
        radius * self.direction.angle_between(*destination)
    }
}

impl CelestialBody {
    /// Build a CPU terrain cache for this body, or return `None` for a star.
    /// Reuse the sampler until you change the terrain settings.
    pub fn sampler(&self) -> Option<SurfaceSampler> {
        match self.kind {
            BodyKind::Planet(w) => Some(w.sampler(Body::Planet)),
            BodyKind::Moon(w) => Some(w.sampler(Body::Moon)),
            BodyKind::Sun(_) => None,
        }
    }

    /// Find the point on the reference sphere under a camera ray.
    ///
    /// The returned direction turns with the body. You can pass it straight
    /// to [`SurfaceSampler::site`] to find the ground beneath that point.
    ///
    /// ```
    /// use bevy::prelude::*;
    /// use bevy_planet_engine::prelude::*;
    ///
    /// let body = CelestialBody::planet(42, 2.0, 1.0);
    /// let pose = GlobalTransform::from_translation(Vec3::X * 5.0);
    /// let ray = Ray3d::new(Vec3::new(5.0, 0.0, 8.0), Dir3::NEG_Z);
    /// let hit = body.map_hit(&pose, ray).unwrap();
    /// assert_eq!(hit.distance, 6.0);
    /// assert_eq!(hit.direction, Dir3::Z);
    /// ```
    ///
    /// A ray that starts inside the sphere hits the far side. A miss or a
    /// singular transform returns `None`. At close range, raycast the mesh
    /// if the outline of a mountain matters to the result.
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
        let raw = crate::World::default().raw_sampler(Body::Planet);
        let mut found = [false; 3];
        for i in 0..256 {
            let a = i as f32 * 0.11;
            let dir = Dir3::new(Vec3::new(a.cos(), (a * 3.).sin(), a.sin())).unwrap();
            let land = planet.site(dir);
            let crater = moon.site(dir);
            assert!(land.radius() >= 1. && land.depth >= 0.);
            let h = raw.sample(*dir).x;
            if h < 0. {
                assert_eq!(land.elevation, h);
                assert_eq!(land.depth, -h);
                assert_eq!(land.radius(), 1.);
            }
            assert_eq!(crater.depth, 0.);
            assert_eq!(crater.radius(), 1. + crater.elevation);
            found[0] |= land.depth > 0.;
            found[1] |= land.elevation > 0.;
            found[2] |= crater.elevation < 0.;
        }
        assert!(found.into_iter().all(|seen| seen));
    }
}
