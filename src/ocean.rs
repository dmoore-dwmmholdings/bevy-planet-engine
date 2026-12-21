//! Ocean quantities are measured in meters and seconds, independently of Bevy transforms.
use crate::{World, noise::unit};
use bevy::{prelude::*, render::render_resource::ShaderType};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterSettings {
    pub radius_m: f32,
    pub gravity_m_s2: f32,
    /// Fully developed sea at this wind speed when the weather wind multiplier is 1.
    pub wind_m_s: f32,
    pub tides: f32,
    pub runoff: f32,
}
impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            radius_m: 100_000.,
            gravity_m_s2: 9.81,
            wind_m_s: 10.,
            tides: 1.,
            runoff: 1.,
        }
    }
}

pub const MODES: usize = 16;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct Ocean {
    /// Local great-circle propagation axes and angular wave numbers in rad/m.
    pub axes: [Vec4; MODES],
    /// Amplitude (m), phase (rad), angular frequency (rad/s).
    pub waves: [Vec4; MODES],
    /// Symmetric, trace-free equilibrium tide tensor, in meters.
    pub tide: [Vec4; 3],
    /// Physical radius, tidal gain, river gain and surface gravity.
    pub scale: Vec4,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WaterSample {
    pub tide_m: f32,
    pub wave_m: f32,
    pub vertical_speed_m_s: f32,
    pub normal: Vec3,
}
impl WaterSample {
    pub fn elevation_m(self) -> f32 {
        self.tide_m + self.wave_m
    }
}

impl World {
    /// A deterministic logarithmic quadrature of the Pierson–Moskowitz spectrum.
    pub fn ocean(&self, seconds: f32) -> Ocean {
        let water = self.profile.water;
        let gravity = water.gravity_m_s2.clamp(0.5, 40.);
        let wind = self.profile.weather.wind.clamp(-2., 2.);
        let speed = (water.wind_m_s * wind.abs()).clamp(0., 32.);
        let mut result = Ocean {
            scale: Vec4::new(
                water.radius_m.clamp(20_000., 20_000_000.),
                water.tides.clamp(0., 5.),
                water.runoff.clamp(0., 3.),
                gravity,
            ),
            ..default()
        };
        if speed < 0.5 {
            return result;
        }
        let peak = TAU * 0.13 * gravity / speed;
        let log_step = (8.0_f32 / 0.62).ln() / MODES as f32;
        for i in 0..MODES {
            let key = self.seed ^ ((i as u32 + 1) * 3241);
            let omega = peak * 0.62 * ((i as f32 + 0.5) * log_step).exp();
            let k = omega * omega / gravity;
            let spectrum =
                0.0081 * gravity.powi(2) * (-1.25 * (peak / omega).powi(4)).exp() / omega.powi(5);
            let a = (2. * spectrum * omega * log_step).sqrt();
            let angle = 0.32 + 1.7 * (unit(key) - 0.5);
            let axis = Vec3::new(angle.cos(), 0.85 * (unit(key ^ 17) - 0.5), angle.sin())
                .normalize()
                * wind.signum();
            result.axes[i] = axis.extend(k);
            let phase = (TAU * unit(key ^ 48) - seconds * omega).rem_euclid(TAU);
            result.waves[i] = Vec4::new(a, phase, omega, 0.);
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
    fn waves_have_physical_periods_and_speeds() {
        let w = World::default();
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
        bigger.profile.water.radius_m *= 2.;
        assert_eq!(sea.waves, bigger.ocean(0.).waves);
        bigger.profile.weather.wind = 0.;
        assert_eq!(bigger.ocean(5.).sample(p).wave_m, 0.);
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
