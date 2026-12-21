//! Deterministic spherical, planar and side-view terrain for Bevy.
mod flat;
mod flat_render;
pub use flat::{FlatChunk, FlatSample, FlatTerrain};
pub use flat_render::{FlatPending, FlatTerrainPlugin, FlatWorld};
mod landscape;
mod landscape_render;
pub use landscape::{Ground2d, Landscape2d};
pub use landscape_render::Landscape2dPlugin;
pub mod lod;
mod weather;
pub use weather::{Conditions, WeatherFrame, WeatherSettings};
mod noise;
mod ocean;
pub mod rivers;
mod streams;
pub use lod::{LodSettings, TerrainLod, TerrainLodPlugin};
pub use ocean::{Ocean, WaterSample, WaterSettings};
pub use rivers::RiverNetwork;
pub use streams::{RiverPlugin, Rivers};
mod profile;
pub use profile::{Preset, Profile, Terrain};
mod terrain;

pub use terrain::{Body, SurfaceSampler, World};
pub mod material;
mod physics;
mod plugin;
pub use physics::{Gravity, GravityMember, GravityPlugin, Velocity};
pub use plugin::{PlanetPlugin, SkySettings, Starfield};

use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyKind {
    Planet(World),
    Moon(World),
    Sun(Star),
}

/// Display temperature controls tint. Activity controls sunspot coverage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    pub seed: u32,
    pub kelvin: f32,
    pub activity: f32,
}
impl Default for Star {
    fn default() -> Self {
        Self {
            seed: 1,
            kelvin: 5772.0,
            activity: 0.65,
        }
    }
}

/// Put physics components on this root. Generated visuals are separate children.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Transform, Visibility)]
pub struct CelestialBody {
    pub kind: BodyKind,
    /// Nominal sphere collider radius in game units.
    pub radius: f32,
    pub mass: f32,
    pub subdivisions: u16,
}
impl CelestialBody {
    pub fn new(kind: BodyKind, radius: f32, mass: f32) -> Self {
        assert!(radius.is_finite() && radius > 0.0 && mass.is_finite() && mass >= 0.0);
        Self {
            kind,
            radius,
            mass,
            subdivisions: 96,
        }
    }
    pub fn planet(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Planet(World { seed, ..default() }), radius, mass)
    }
    pub fn moon(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Moon(World { seed, ..default() }), radius, mass)
    }
    pub fn sun(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Sun(Star { seed, ..default() }), radius, mass)
    }
    pub fn with_resolution(mut self, subdivisions: u16) -> Self {
        self.subdivisions = subdivisions;
        self
    }
}

/// Seamless 512px detail map. RG encodes local slope and B stores rock tone.
pub fn detail_tile() -> Vec<u8> {
    use bevy::prelude::*;
    const N: usize = 512;
    let mut heights = vec![0.0; N * N];
    for (i, h) in heights.iter_mut().enumerate() {
        let uv = Vec2::new((i % N) as f32, (i / N) as f32) / N as f32;
        let t = uv * uv * (3.0 - 2.0 * uv);
        let value = |a: Vec2| noise::fbm(((uv - a) * 12.0).extend(4.8), 478, 6);
        *h = value(Vec2::ZERO)
            .lerp(value(Vec2::X), t.x)
            .lerp(value(Vec2::Y).lerp(value(Vec2::ONE), t.x), t.y);
    }
    let at = |x: usize, y: usize| heights[(y % N) * N + x % N];
    let byte = |v: f32| ((v * 0.5 + 0.5) * 255.0) as u8;
    let mut bytes = Vec::with_capacity(4 * N * N);
    for y in 0..N {
        for x in 0..N {
            bytes.extend_from_slice(&[
                byte(4.0 * (at(x + N - 1, y) - at(x + 1, y))),
                byte(4.0 * (at(x, y + N - 1) - at(x, y + 1))),
                byte(at(x, y)),
                255,
            ]);
        }
    }
    bytes
}
