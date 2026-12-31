//! Deterministic synoptic weather in body-local space.
use crate::{World, noise::unit};
use bevy::{prelude::*, render::render_resource::ShaderType};
use std::f32::consts::TAU;

/// Controls for one planet. The host clock is SkySettings::seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WeatherSettings {
    /// Signed wind multiplier in -2..=2.
    pub wind: f32,
    /// Storm intensity in 0..=2. Zero leaves fair-weather clouds.
    pub storms: f32,
    /// Weather clock multiplier in 0..=4.
    pub speed: f32,
    /// Near-surface aerosol density multiplier in 0..=3.
    pub haze: f32,
    /// Relative optical density of the low, middle and high planetary cloud decks.
    pub cloud_layers: Vec3,
    /// Nominal cloud base as a fraction of atmosphere height (18/70 to 29/70).
    pub cloud_base: f32,
    /// Weather seconds and wind radians at time zero, for continuous rate edits.
    pub offsets: Vec2,
}
impl Default for WeatherSettings {
    fn default() -> Self {
        Self {
            wind: 1.,
            storms: 1.,
            speed: 1.,
            haze: 1.,
            cloud_layers: Vec3::ONE,
            cloud_base: 24. / 70.,
            offsets: Vec2::ZERO,
        }
    }
}

impl WeatherSettings {
    fn clock(&self, seconds: f32) -> Vec2 {
        let t = seconds * self.speed.clamp(0., 4.) + self.offsets.x;
        Vec2::new(t, t * self.wind.clamp(-2., 2.) * 0.011 + self.offsets.y)
    }
    /// Change rates at the host's current time without moving the clouds.
    pub fn set_rates(&mut self, seconds: f32, speed: f32, wind: f32) {
        let now = self.clock(seconds);
        self.speed = speed.clamp(0., 4.);
        self.wind = wind.clamp(-2., 2.);
        self.offsets = Vec2::new(
            now.x - seconds * self.speed,
            now.y - now.x * self.wind * 0.011,
        );
    }
}

/// Regional intensity, independent of camera, terrain LOD and cloud wisps.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Conditions {
    /// Normalized local storm strength.
    pub storm: f32,
    /// Normalized local rain intensity, independent of individual rendered shafts.
    pub precipitation: f32,
}

/// A snapshot of the moving pressure systems and visual cloud settings for one planet.
#[derive(ShaderType, Debug, Default, Clone, Copy, PartialEq)]
pub struct WeatherFrame {
    /// Each storm has a center direction in XYZ and a strength from 0 to 1 in W.
    pub systems: [Vec4; 4],
    /// Weather time in seconds, wind displacement in radians, haze and cloud cover.
    pub state: Vec4,
    /// Low, middle and high extinction multipliers and nominal base in planet radii.
    pub layers: Vec4,
    /// Shell depth, outer radius, vertical stretch and inverse stretch for optical integration.
    pub air: Vec4,
    /// Middle and high deck bounds in planet radii.
    pub decks: Vec4,
    /// Ordinary and storm cloud ceilings in planet radii.
    pub tops: Vec2,
}
impl World {
    /// Seek directly to a time in seconds. No integration history is required.
    pub fn weather(&self, seconds: f32) -> WeatherFrame {
        let a = self.atmosphere();
        if a.height_m == 0. {
            return WeatherFrame::default();
        }
        let c = a.cloud_layers;
        let radius = self.profile.physics.radius();
        let stretch = a.height_radii / 0.07;
        let settings = self.profile.weather;
        let [t, drift] = settings.clock(seconds).to_array();
        let water = self.profile.clouds.clamp(0., 2.);
        let humidity = (1. + self.profile.moisture * 0.6).clamp(0.25, 1.4);
        let layers = settings.cloud_layers.clamp(Vec3::ZERO, Vec3::splat(2.));
        let strength = settings.storms.clamp(0., 2.) * water.min(1.) * humidity * layers.x.min(1.);
        let seed = self.seed;
        let offset = TAU * unit(seed);
        let systems = std::array::from_fn(|i| {
            let key = seed ^ ((i as u32 + 1) * 719);
            let phase = TAU * unit(key) + t * (0.042 + 0.048 * unit(key ^ 244));
            let life = 0.5 + 0.5 * phase.cos();
            let amp = (strength * (0.13 + 0.87 * life)).min(1.);
            let side = if i % 2 == 0 { 1. } else { -1. };
            let lat = side * (0.19 + 0.38 * unit(key ^ 12) + 0.10 * (phase * 0.45).sin());
            let longitude = offset
                + i as f32 * TAU / 4.
                + 0.31 * unit(key ^ 96)
                + drift * (0.72 + 0.57 * unit(key ^ 500));
            let (s, c) = longitude.sin_cos();
            Vec3::new(s * lat.cos(), lat.sin(), c * lat.cos()).extend(amp)
        });
        WeatherFrame {
            systems,
            layers: layers.extend(c.low_base_m / radius),
            air: Vec4::new(a.height_radii, a.outer_radius, stretch, stretch.recip()),
            decks: Vec4::new(c.middle_m[0], c.middle_m[1], c.high_m[0], c.high_m[1]) / radius,
            tops: Vec2::new(c.low_top_m, c.storm_top_m) / radius,
            state: Vec4::new(t, drift, settings.haze.clamp(0., 3.), water),
        }
    }
}

impl WeatherFrame {
    /// Estimate storm strength and precipitation at a point on the planet.
    /// Rain peaks in the ring around a storm's calm center.
    pub fn sample(&self, direction: Dir3) -> Conditions {
        // Keep the radial envelopes in sync with storm_field in surface.wesl.
        let mut out = Conditions::default();
        for &system in &self.systems {
            let distance = system.truncate().distance(*direction);
            let ring =
                (1. - smoothstep(0.065, 0.39, distance)) * smoothstep(0.013, 0.054, distance);
            out.storm = out.storm.max(system.w * ring);
        }
        out.precipitation = smoothstep(0.30, 0.89, out.storm);
        out
    }
}
fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeking_and_freezing_weather_are_repeatable() {
        let mut world = World::default();
        let start = world.weather(0.);
        let later = world.weather(23.);
        assert_ne!(start, later);
        assert_eq!(later, world.weather(23.));
        assert!(
            later
                .systems
                .iter()
                .all(|s| s.truncate().is_normalized() && (0.0..=1.0).contains(&s.w))
        );
        let original = world;
        world.profile.weather.speed = 0.;
        assert_eq!(world.weather(126.), start);
        world.profile.weather.speed = 2.;
        assert_eq!(world.weather(11.5), later);
        world.profile.weather.wind = -1.;
        assert_ne!(world.weather(11.5).systems, later.systems);
        assert!(original.same_landscape(&world));
        world.seed += 1;
        assert_ne!(world.weather(0.), start);
    }

    #[test]
    fn live_rate_changes_preserve_positions_and_pause_at_current_time() {
        let mut w = World::default();
        let before = w.weather(53.);
        w.profile.weather.set_rates(53., 0., -1.);
        let paused = w.weather(150.);
        assert_eq!(before, paused);
        w.profile.weather.set_rates(150., 2., -1.);
        assert_eq!(paused, w.weather(150.));
        assert!(w.weather(151.).state.y < paused.state.y);
    }

    #[test]
    fn cloud_decks_are_independent_and_bounded() {
        let mut w = World::default();
        w.profile.weather.cloud_layers = Vec3::new(-1., 0.5, 3.);
        w.profile.weather.cloud_base = 1.;
        let frame = w.weather(12.);
        assert_eq!(frame.layers.truncate(), Vec3::new(0., 0.5, 2.));
        assert!((frame.layers.w / frame.air.x - 29. / 70.).abs() < 1e-6);
        assert!(frame.systems.iter().all(|s| s.w == 0.));
        assert!(w.same_landscape(&World::default()));
    }

    #[test]
    fn storm_eyewall_and_dry_controls() {
        let mut w = World::default();
        w.profile.weather.storms = 2.;
        let frame = w.weather(0.);
        let s = frame
            .systems
            .iter()
            .max_by(|a, b| a.w.total_cmp(&b.w))
            .unwrap();
        let center = Dir3::new(s.truncate()).unwrap();
        let wall = Dir3::new(*center + center.any_orthonormal_vector() * 0.06).unwrap();
        assert_eq!(frame.sample(center), Conditions::default());
        assert!(frame.sample(wall).precipitation > 0.6);
        w.profile.weather.storms = 0.;
        assert_eq!(w.weather(0.).sample(wall), Conditions::default());
        w.profile.weather.storms = 2.;
        w.profile.clouds = 0.;
        assert_eq!(w.weather(0.).sample(wall), Conditions::default());
    }
}
