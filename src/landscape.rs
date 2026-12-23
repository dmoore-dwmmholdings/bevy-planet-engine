//! Side-view game coordinates. The same linear segments feed the renderer and physics.
use crate::{
    Terrain, World,
    noise::{fbm, noise},
};
use bevy::prelude::*;

/// Attach to an orthographic Camera2d with Landscape2dPlugin, or sample without a renderer.
/// +Y is up. Mean water level is Y = 0. Each segment spans two Bevy units.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Landscape2d {
    /// Seed and profile for the ground, climate and sky.
    pub world: World,
    /// Time offset in seconds. Set animate to false for a host-controlled clock.
    pub seconds: f32,
    /// Advance [`Self::seconds`] automatically when true.
    pub animate: bool,
    /// Fraction of a day. 0 = midnight, 0.25 = sunrise, 0.5 = noon.
    pub day: f32,
    /// Seconds per day. Zero holds the sun still while water and clouds move.
    pub day_length: f32,
}

impl Default for Landscape2d {
    fn default() -> Self {
        Self::new(World::default())
    }
}

/// An interpolated point on the same line segments used to draw the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground2d {
    /// Ground Y in game units, including the bed beneath water.
    pub height: f32,
    /// Upward unit normal to the segment.
    pub normal: Vec2,
    /// Interpolated local moisture.
    pub moisture: f32,
    /// Interpolated local temperature.
    pub temperature: f32,
}

impl Ground2d {
    /// Mean water depth in game units. Volcanic worlds use lava.
    pub fn depth(self) -> f32 {
        (-self.height).max(0.)
    }
}

impl Landscape2d {
    /// Horizontal distance between samples in game units.
    pub const STEP: f32 = 2.;

    /// Start a side view with this terrain and an animated sky.
    pub fn new(world: World) -> Self {
        Self {
            world,
            seconds: 0.,
            animate: true,
            day: 0.32,
            day_length: 240.,
        }
    }

    /// Current time of day in cycles, wrapped into the interval from zero up to one.
    pub fn daylight_phase(&self) -> f32 {
        let elapsed = if self.day_length > 0. {
            self.seconds / self.day_length
        } else {
            0.
        };
        (self.day + elapsed).rem_euclid(1.)
    }

    /// One vertex on the shared grid, packed as height, moisture and temperature.
    pub(crate) fn column(&self, i: i32) -> Vec4 {
        let w = self.world;
        let p = w.profile;
        let seed = w.seed;
        let x = i as f32 * Self::STEP * p.frequency.clamp(0.35, 3.5);
        let at = |u| Vec3::new(u, 1.73, 9.24);
        let warp = 86. * fbm(at(x / 590.), seed ^ 39, 3);
        let u = x + warp;
        let broad = fbm(at(u / 1040.), seed ^ 15, 4);
        let hills = fbm(at(u / 327.), seed ^ 71, 5);
        let ridge = 1. - fbm(at(u / 202.), seed ^ 63, 4).abs().min(1.);
        let micro = fbm(at(x / 34.), seed ^ 109, 4) * p.roughness.clamp(0., 2.);
        let h = match p.terrain {
            Terrain::Continents => 255. * broad + 110. * hills + 27. * ridge + 7. * micro,
            Terrain::Dunes => 100. * broad + 37. * hills + 56. * ridge.powi(3) + 1.4 * micro,
            Terrain::Glaciers => 270. * broad + 156. * hills + 46. * ridge + 10. * micro,
            Terrain::Calderas => {
                let rim = ((broad.abs() - 0.23) * 5.).abs().min(1.);
                164. * (1. - rim) + 112. * hills + 34. * ridge - 96. + 10. * micro
            }
            Terrain::Spires => 127. * broad + 72. * hills + 215. * ridge.powi(7) - 63. + 9. * micro,
            Terrain::Islands => 115. * broad + 164. * hills + 66. * ridge + 5. * micro,
        };
        let height = h * p.relief.clamp(0.1, 2.) - 9500. * w.sea_level;
        let moisture = 0.52 + p.moisture + 0.58 * fbm(at(u / 640.), seed ^ 912, 4);
        let temperature =
            0.59 + p.temperature - height.max(0.) / 510. + 0.19 * noise(at(u / 870.), seed ^ 32);
        Vec4::new(
            height,
            moisture.clamp(0., 1.),
            temperature.clamp(0., 1.),
            0.,
        )
    }

    /// Exact surface at X. At a vertex the normal belongs to the segment on the right.
    pub fn sample(&self, x: f32) -> Ground2d {
        let grid = x / Self::STEP;
        let i = grid.floor() as i32;
        let a = self.column(i);
        let b = self.column(i.saturating_add(1));
        let col = a.lerp(b, grid - grid.floor());
        Ground2d {
            height: col.x,
            normal: Vec2::new(a.x - b.x, Self::STEP).normalize(),
            moisture: col.y,
            temperature: col.z,
        }
    }

    /// Collider vertices in world space. first is a signed grid index, not an X position.
    /// Consecutive strips share their endpoint.
    pub fn polyline(&self, first: i32, segments: u32) -> Vec<Vec2> {
        (0..=segments)
            .map(|n| {
                let i = first
                    .checked_add_unsigned(n)
                    .expect("terrain index overflow");
                Vec2::new(i as f32 * Self::STEP, self.column(i).x)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preset;
    #[test]
    fn joined_strips_match_the_ground_across_zero() {
        for preset in Preset::ALL {
            let l = Landscape2d::new(preset.world(u32::MAX));
            let left = l.polyline(-32, 32);
            let right = l.polyline(0, 32);
            assert_eq!(left.last(), right.first());
            for edge in left.windows(2).chain(right.windows(2)) {
                let mid = edge[0].midpoint(edge[1]);
                let s = l.sample(mid.x);
                assert!((s.height - mid.y).abs() < 0.0001);
                assert!(s.normal.is_normalized() && s.normal.y > 0.);
                assert!(s.normal.dot(edge[1] - edge[0]).abs() < 0.001);
                assert!(s.depth() >= 0.);
            }
        }
    }

    #[test]
    fn clock_and_sky_edits_leave_physics_alone() {
        let mut l = Landscape2d::default();
        let original = l.polyline(88, 64);
        l.seconds = l.day_length * 2.25;
        l.world.profile.sky = 0xff1177;
        assert!((l.daylight_phase() - 0.57).abs() < 0.00001);
        assert_eq!(original, l.polyline(88, 64));
        l.world.seed += 1;
        assert_ne!(original, l.polyline(88, 64));
        let before = l.sample(-75.).height;
        l.world.sea_level += 0.01;
        assert!((l.sample(-75.).height - before + 95.).abs() < 0.0001);
    }
}
