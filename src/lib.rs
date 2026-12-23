//! Seeded worlds for Bevy 0.20 games.
//!
//! Start with [`PlanetPlugin`] for spherical worlds. It registers embedded
//! shaders and creates visual children under your [`CelestialBody`] entities.
//! The game supplies its own camera, input, simulation and lighting for ordinary
//! Bevy meshes. No external asset directory is required by the engine.
//!
//! # A planet in a game
//!
//! ```no_run
//! use bevy::prelude::*;
//! use bevy_planet_engine::prelude::*;
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, PlanetPlugin))
//!         .add_systems(Startup, |mut commands: Commands| {
//!             commands.spawn((Camera3d::default(), Transform::from_xyz(0., 0., 4.)));
//!             commands.spawn(Starfield);
//!             commands.spawn(CelestialBody::planet(42, 1., 1.));
//!         })
//!         .run();
//! }
//! ```
//!
//! # From map orders to surface positions
//!
//! Pick the nearest [`CelestialBody::map_hit`] from the camera ray. Store a
//! stable game ID and a body-local direction for each destination. After a
//! load, resolve that ID to a fresh entity. Use one [`SurfaceSampler`] per
//! terrain recipe, even if many units share the surface.
//!
//! ```
//! use bevy::prelude::*;
//! use bevy_planet_engine::prelude::*;
//!
//! let recipe = Preset::Lagoon.world(17);
//! let body = CelestialBody::new(BodyKind::Planet(recipe), 20., 5.);
//! let terrain = body.sampler().unwrap();
//! let pose = GlobalTransform::from_translation(Vec3::X * 100.);
//! let ray = Ray3d::new(Vec3::new(100., 0., 50.), Dir3::NEG_Z);
//! let hit = body.map_hit(&pose, ray).unwrap();
//! let site = terrain.site(hit.direction);
//! let local = site.local_position(body.radius, 0.05);
//! let world_position = pose.transform_point(local);
//! assert_eq!(hit.distance, 30.);
//! assert!(world_position.z >= 20.);
//! let conditions = recipe.weather(30.).sample(site.direction);
//! assert!((0.0..=1.0).contains(&conditions.storm));
//! ```
//!
//! Use the local translation for a unit parented to the body. Use the
//! transformed position for an independent ship. Keep strategic coordinates
//! in your own high-precision frame and project to nearby Bevy coordinates
//! before picking or rendering. Terrain queries ignore camera detail changes.
//!
//! # Choose a subsystem
//!
//! | Goal | Entry points |
//! | --- | --- |
//! | Customize geography and biomes | [`Preset::world`], [`Profile`], [`Terrain`] |
//! | Set the clock and query weather | [`SkySettings`], [`World::weather`], [`WeatherFrame::sample`] |
//! | Query water and rivers | [`World::ocean`], [`Ocean::sample`], [`RiverNetwork`] |
//! | Budget close views | [`LodSettings`], [`IgnoreTerrainLod`] |
//! | Opt into fixed-step gravity | [`GravityPlugin`], [`GravityMember`], [`Velocity`] |
//! | Stream an XZ terrain grid | [`FlatTerrainPlugin`], [`FlatWorld`], [`FlatTerrain::sample`] |
//! | Draw a side-scrolling world | [`Landscape2dPlugin`], [`Landscape2d::sample`] |
//!
//! See the [playable RTS example](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/examples/rts.rs)
//! for input, multiple bodies and moving units.
#![warn(missing_docs)]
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
/// Low-level materials and texture builders for custom render pipelines.
pub mod material;
mod physics;
mod plugin;
mod site;
pub use lod::IgnoreTerrainLod;
pub use physics::{Gravity, GravityMember, GravityPlugin, Velocity};
pub use plugin::{PlanetPlugin, SkySettings, Starfield};
pub use site::{MapHit, SurfaceSite};

/// Spherical gameplay types. The generator is aliased to avoid shadowing Bevy's ECS World.
pub mod prelude {
    pub use crate::{
        Body, BodyKind, CelestialBody, Gravity, GravityMember, GravityPlugin, IgnoreTerrainLod,
        LodSettings, MapHit, PlanetPlugin, Preset, Profile, SkySettings, Starfield, SurfaceSampler,
        SurfaceSite, Terrain, Velocity, World as PlanetWorld,
    };
}

use bevy::prelude::*;

/// Recipe carried by a [`CelestialBody`]. Change this to regenerate the visuals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyKind {
    /// Terrain, atmosphere, water and weather.
    Planet(World),
    /// Rocky surface with seeded impacts and no ocean.
    Moon(World),
    /// Luminous star with a corona.
    Sun(Star),
}

/// Display temperature controls tint. Activity controls sunspot coverage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Star {
    /// Pattern seed for surface granulation and spots.
    pub seed: u32,
    /// Photosphere color temperature in kelvin.
    pub kelvin: f32,
    /// Relative sunspot coverage.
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
    /// Generation recipe for this body.
    pub kind: BodyKind,
    /// Nominal sphere collider radius in game units.
    pub radius: f32,
    /// Nonnegative mass in game units. Used for gravity and tidal ratios.
    pub mass: f32,
    /// Base icosphere subdivisions per edge. The default is 96.
    pub subdivisions: u16,
}
impl CelestialBody {
    /// Create a root from a custom recipe. Panics for a nonpositive radius, negative mass or nonfinite inputs.
    pub fn new(kind: BodyKind, radius: f32, mass: f32) -> Self {
        assert!(radius.is_finite() && radius > 0.0 && mass.is_finite() && mass >= 0.0);
        Self {
            kind,
            radius,
            mass,
            subdivisions: 96,
        }
    }
    /// Create a temperate planet using the default climate and a specific seed.
    pub fn planet(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Planet(World { seed, ..default() }), radius, mass)
    }
    /// Create a cratered moon. Adjust [`World::impacts`] for a custom crater count.
    pub fn moon(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Moon(World { seed, ..default() }), radius, mass)
    }
    /// Create a star that illuminates nearby procedural surfaces.
    pub fn sun(seed: u32, radius: f32, mass: f32) -> Self {
        Self::new(BodyKind::Sun(Star { seed, ..default() }), radius, mass)
    }
    /// Set the base mesh density. Cost grows quadratically with the subdivision count.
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
