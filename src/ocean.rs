//! Ocean quantities are measured in meters and seconds, independently of Bevy transforms.
use crate::{World, noise::unit};
use bevy::{prelude::*, render::render_resource::ShaderType};
use std::f32::consts::TAU;

/// Physical ocean parameters, independent of the rendered radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterSettings {
    /// Fully developed sea at this wind speed when the weather wind multiplier is 1.
    pub wind_m_s: f32,
    /// Gain on the equilibrium tide.
    pub tides: f32,
    /// Multiplier for water entering river catchments.
    pub runoff: f32,
}
impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            wind_m_s: 10.,
            tides: 1.,
            runoff: 1.,
        }
    }
}

// Keep in sync with the Sea uniform in surface.wesl.
pub const MODES: usize = 64;

/// Time-specific wave spectrum and tidal tensor returned by [`World::ocean`].
#[derive(Clone, Copy, Debug, ShaderType)]
pub struct Ocean {
    /// Local great-circle propagation axes and angular wave numbers in rad/m.
    pub axes: [Vec4; MODES],
    /// Amplitude (m), phase (rad), angular frequency (rad/s), and the
    /// summed slope variance from this frequency to the end of the band.
    pub waves: [Vec4; MODES],
    /// XYZ hold the symmetric, trace-free equilibrium tide tensor in meters.
    /// The first row's W stores a conservative shoreline bound in meters.
    pub tide: [Vec4; 3],
    /// Physical radius, tidal gain, river gain and surface gravity.
    pub scale: Vec4,
    /// Prevailing direction in body space and effective speed in m/s.
    pub wind: Vec4,
}

impl Default for Ocean {
    fn default() -> Self {
        Self {
            axes: [Vec4::ZERO; MODES],
            waves: [Vec4::ZERO; MODES],
            tide: [Vec4::ZERO; 3],
            scale: Vec4::ZERO,
            wind: Vec4::ZERO,
        }
    }
}

/// Instantaneous free-surface displacement and velocity at one direction.
#[derive(Debug, Default, Clone, Copy)]
pub struct WaterSample {
    /// Signed tidal displacement in meters.
    pub tide_m: f32,
    /// Signed wave displacement in meters.
    pub wave_m: f32,
    /// Outward wave velocity in meters per second.
    pub vertical_speed_m_s: f32,
    /// Body-local wave normal.
    pub normal: Vec3,
}
impl WaterSample {
    /// Combined tidal and wave displacement above mean sea level in meters.
    pub fn elevation_m(self) -> f32 {
        self.tide_m + self.wave_m
    }
}

impl World {
    /// A deterministic logarithmic quadrature of the Pierson–Moskowitz spectrum.
    pub fn ocean(&self, seconds: f32) -> Ocean {
        let water = self.profile.water;
        let gravity = self.profile.physics.gravity();
        let wind = self.profile.weather.wind.clamp(-2., 2.);
        let speed = (water.wind_m_s * wind.abs()).clamp(0., 32.);
        let mut result = Ocean {
            scale: Vec4::new(
                self.profile.physics.radius(),
                water.tides.clamp(0., 5.),
                water.runoff.clamp(0., 3.),
                gravity,
            ),
            ..default()
        };
        if speed < 0.5 {
            return result;
        }
        let heading = 0.32_f32;
        let along = Vec3::new(heading.cos(), 0., heading.sin()) * wind.signum();
        let across = along.cross(Vec3::Y);
        result.wind = along.extend(speed);
        let rotation = TAU * unit(self.seed ^ 0x4aec);
        let peak = TAU * 0.13 * gravity / speed;
        let log_step = (8.0_f32 / 0.62).ln() / MODES as f32;
        for i in 0..MODES {
            let key = self.seed ^ ((i as u32 + 1) * 3241);
            let omega = peak * 0.62 * ((i as f32 + 0.2 + 0.6 * unit(key ^ 31)) * log_step).exp();
            let k = omega * omega / gravity;
            let spectrum =
                0.0081 * gravity.powi(2) * (-1.25 * (peak / omega).powi(4)).exp() / omega.powi(5);
            let a = (2. * spectrum * omega * log_step).sqrt();
            // Successive frequencies spiral around the wind axis. A broad
            // spread near the peak prevents a single family of long ridges.
            let azimuth = rotation + i as f32 * 2.399_963_1 + 0.5 * unit(key);
            let spread = (0.32 + 0.85 * unit(key ^ 17)) * (omega / peak).sqrt().min(1.28);
            let lateral = across * azimuth.cos() + Vec3::Y * azimuth.sin();
            let axis = along * spread.cos() + lateral * spread.sin();
            result.axes[i] = axis.extend(k);
            let phase = (TAU * unit(key ^ 48) - seconds * omega).rem_euclid(TAU);
            result.waves[i] = Vec4::new(a, phase, omega, 0.);
        }
        let mut variance = 0.;
        for (a, w) in result.axes.iter().zip(&mut result.waves).rev() {
            // Phase and pixel filtering cannot increase a mode beyond its amplitude.
            result.tide[0].w += w.x.abs();
            variance += 0.5 * (a.w * w.x).powi(2);
            w.w = variance;
        }
        result
    }
}

impl Ocean {
    /// Add a degree-two equilibrium tide. Offset is in units of the
    /// planet radius, in body-local axes. Masses must share the same units.
    pub fn add_tide(&mut self, offset: Vec3, mass_ratio: f32) {
        let distance = offset.length();
        if distance <= 1. || mass_ratio <= 0. {
            return;
        }
        let axis = offset / distance;
        let height = (self.scale.x * mass_ratio / distance.powi(3)).min(4.) * self.scale.y;
        // Each source contributes at most its axial height.
        self.tide[0].w += height;
        for (row, basis) in self.tide.iter_mut().zip([Vec3::X, Vec3::Y, Vec3::Z]) {
            *row += (0.5 * height * (3. * axis.dot(basis) * axis - basis)).extend(0.);
        }
    }

    /// Free-surface prediction before terrain clipping or render filtering.
    pub fn sample(&self, dir: Dir3) -> WaterSample {
        let p = *dir;
        let tensor_p = Vec3::from_array(self.tide.map(|r| r.truncate().dot(p)));
        let mut s = WaterSample {
            tide_m: tensor_p.dot(p),
            ..default()
        };
        let mut slope = Vec3::ZERO;
        for (axis, wave) in self.axes.iter().zip(self.waves) {
            let d = axis.truncate().dot(p).clamp(-1., 1.);
            let phase = d.asin() * self.scale.x * axis.w + wave.y;
            let (sin, cos) = phase.sin_cos();
            s.wave_m += wave.x * sin;
            s.vertical_speed_m_s -= wave.z * wave.x * cos;
            slope += (axis.truncate() - p * d).normalize_or_zero() * (axis.w * wave.x * cos);
        }
        s.normal = (p - slope).normalize();
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shoreline_bound_includes_low_gravity_crests_and_multiple_tides() {
        let mut world = World {
            seed: 42,
            ..default()
        };
        world.profile.physics.radius_m = 20_000.;
        let mut ocean = world.ocean(500.);
        let crest = ocean.sample(Dir3::NEG_X).wave_m;
        assert!(crest > 0.002 * ocean.scale.x);
        let waves = ocean.tide[0].w;
        assert!(waves >= crest);
        ocean.add_tide(Vec3::X * 10., 0.1);
        ocean.add_tide(Vec3::X * 10., 0.1);
        assert!((ocean.tide[0].w - waves - 4.).abs() < 0.001);
        assert!(ocean.sample(Dir3::NEG_X).elevation_m() <= ocean.tide[0].w);
    }

    #[test]
    fn waves_have_physical_periods_and_speeds() {
        let mut w = World::default();
        w.profile.physics.gravity_m_s2 = Some(9.81);
        let sea = w.ocean(0.);
        for (a, b) in sea.axes.iter().zip(sea.waves) {
            assert!((a.w * 9.81 - b.z * b.z).abs() < 1e-5);
        }
        let p = Dir3::Z;
        let s = sea.sample(p);
        let dt = 0.03;
        let v = (w.ocean(dt).sample(p).wave_m - w.ocean(-dt).sample(p).wave_m) / (2. * dt);
        assert!((v - s.vertical_speed_m_s).abs() < 0.015);
        let mut bigger = w;
        bigger.profile.physics.radius_m *= 2.;
        assert_eq!(sea.waves, bigger.ocean(0.).waves);
        bigger.profile.weather.wind = 0.;
        assert_eq!(bigger.ocean(5.).sample(p).wave_m, 0.);
    }
    #[test]
    fn peak_waves_cover_multiple_directions_and_preserve_energy() {
        let mut world = World::default();
        for seed in [0, 1, 42, 32841, u32::MAX] {
            world.seed = seed;
            let ocean = world.ocean(0.);
            let mut energy = 0.;
            let mut lateral = Vec2::ZERO;
            let mut last_k = 0.;
            for (axis, wave) in ocean.axes.iter().zip(ocean.waves) {
                // The shader stops at the first unresolved frequency.
                assert!(axis.w > last_k);
                last_k = axis.w;
                let dir = axis.truncate();
                assert!(dir.is_normalized());
                let side = ocean.wind.truncate().cross(Vec3::Y);
                let components = Vec2::new(dir.dot(side), dir.y);
                lateral += components * components * wave.x.powi(2);
                energy += wave.x.powi(2);
            }
            assert!(lateral.min_element() > 0.08 * energy);
            // Integral of the PM spectrum over positive angular frequencies.
            let peak = TAU * 0.13 * ocean.scale.w / ocean.wind.w;
            let variance = 0.0081 * ocean.scale.w.powi(2) / (5. * peak.powi(4));
            assert!((0.5 * energy / variance - 1.).abs() < 0.03);
        }
    }

    #[test]
    fn tides_have_two_maxima_and_inverse_cube_falloff() {
        let mut sea = World::default().ocean(0.);
        sea.add_tide(Vec3::X * 10., 0.01);
        for d in [Dir3::X, Dir3::NEG_X] {
            assert!((sea.sample(d).tide_m - 1.).abs() < 1e-6);
        }
        assert!((sea.sample(Dir3::Y).tide_m + 0.5).abs() < 1e-6);
        sea.add_tide(Vec3::X * 20., 0.01);
        assert!((sea.sample(Dir3::X).tide_m - 1.125).abs() < 1e-6);
    }
}
