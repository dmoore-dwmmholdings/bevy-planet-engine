//! Generate planets, moons and stars from a seed in Bevy.
//!
//! A [`World`] holds everything you need to recreate a landscape. You can turn it
//! into a [mesh](World::mesh), [sample](World::sampler) the height of the ground
//! or let [`PlanetPlugin`] render it with water and an atmosphere. All three paths
//! use the same terrain generator.
//!
//! # Render a planet
//!
//! This small app opens on a chain of islands. If you're adding a planet to an
//! existing scene, register the plugin after Bevy's default plugins and use your
//! own camera. The [`Starfield`] is optional.
//!
//! ```no_run
//! use bevy::prelude::*;
//! use bevy_planet_engine::prelude::*;
//!
//! fn main() {
//!     App::new()
//!         .add_plugins((DefaultPlugins, PlanetPlugin))
//!         .add_systems(Startup, setup)
//!         .run();
//! }
//!
//! fn setup(mut commands: Commands) {
//!     let world = Preset::Lagoon.world(42);
//!     commands.spawn(CelestialBody::new(BodyKind::Planet(world), 1.0, 1.0));
//!     commands.spawn(Starfield);
//!     commands.spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 4.0)));
//! }
//! ```
//!
//! The two numbers after the planet specify its radius and mass. The plugin
//! attaches the surface and sky to the [`CelestialBody`] entity, so moving or
//! rotating that entity carries the whole planet with it.
//!
//! # Keep the islands and change the climate
//!
//! [`Preset::world`] gives you a starting point. Here the islands keep their
//! shape while the sky turns peach and the clouds thin out. You can try this
//! before spawning the planet or edit the [`CelestialBody::kind`] on an existing
//! entity.
//!
//! ```
//! use bevy_planet_engine::prelude::*;
//!
//! let mut world = Preset::Lagoon.world(42);
//! let original = world;
//! world.profile.sky = 0xffaa75;
//! world.profile.clouds = 0.25;
//! assert!(world.same_landscape(&original));
//!
//! world.sea_level += 0.002;
//! assert!(!world.same_landscape(&original));
//! ```
//!
//! The sea level change floods low ground, so the plugin rebuilds the mesh.
//! For finer control over landforms, colors and climate, see [`Profile`].
//!
//! # Find the waterline
//!
//! Think of a direction as a pin on a globe. It always points from the center
//! toward the same place on the surface, even as the globe turns. A
//! [`SurfaceSampler`] lets you measure the terrain at that point without a camera
//! or renderer.
//!
//! ```
//! use bevy::prelude::*;
//! use bevy_planet_engine::prelude::*;
//!
//! let world = Preset::Lagoon.world(42);
//! let terrain = world.sampler(Body::Planet);
//! let site = terrain.site(Dir3::Z);
//! let depth_m = site.depth * world.profile.physics.radius_m;
//!
//! assert!(depth_m >= 0.0);
//! assert_eq!(site.radius(), terrain.radius(Dir3::Z));
//! ```
//!
//! [`SurfaceSite::depth`] measures from the local river or lake surface, or mean sea level
//! down to the bed. For ocean waves
//! passing overhead, evaluate [`World::ocean`] at the time you want and call
//! [`Ocean::sample`] with the same direction. [`World::weather`] gives you a
//! snapshot of the storms at that time.
//!
//! # Explore further
//!
//! * To find the point under the cursor, pass a camera ray to
//!   [`CelestialBody::map_hit`] for the reference sphere. For precise picking use
//!   [`GroundIndex::raycast`] on displayed terrain or [`CollisionTile::raycast`]
//!   on the simulation grid. [`Deformation::surface`] includes live damage.
//! * For a close flight over the surface, tune [`LodSettings`]. You can exclude
//!   a second camera from refinement by adding [`IgnoreTerrainLod`].
//! * To put a moon in orbit, add [`GravityPlugin`] and give each participating
//!   body a [`GravityMember`]. A body with [`Velocity`] moves under gravity.
//! * For a landscape that extends across a plane, use [`FlatTerrainPlugin`].
//!   [`Landscape2dPlugin`] draws a side view on a 2D camera.
#![warn(missing_docs)]
mod bake;
pub use bake::PlanetBake;
mod branches;
pub use branches::Branch;
mod channels;
mod collision;
mod hydrology;
pub use collision::{CollisionTile, TerrainHit};
pub use hydrology::{Crossing, SurfaceQuery, WaterInfo, WaterKind};
mod lakes;
pub use lakes::Lake;
pub mod deformation;
pub use deformation::{Deformation, Impact, TerrainRevision, Tread};
mod contact;
pub use contact::{
    ContactError, ContactPatch, GroundIndex, GroundSeat, OrientedFootprint, SurfaceProbe,
    UprightFootprint,
};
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
mod atmosphere;
mod noise;
pub use atmosphere::{AtmosphereHeight, CloudAltitudes, PlanetPhysics, ResolvedAtmosphere};
mod ocean;
pub mod rivers;
pub mod scatter;
mod streams;
pub use lod::{LodSettings, TerrainLod, TerrainLodPlugin, TerrainRefinement};
pub use ocean::{Ocean, WaterSample, WaterSettings};
pub use rivers::RiverNetwork;
pub use streams::{RiverPlugin, Rivers, TiledWater};
mod profile;
pub use profile::{Preset, Profile, Terrain};
mod terrain;

pub use terrain::{Body, SurfaceSampler, World};
/// Low-level materials and texture builders for custom render pipelines.
pub mod material;
mod physics;
mod plugin;
mod presentation;
pub use presentation::{CanopyMask, PropDetail, PropPalette, PropPresentation};
mod site;
pub use lod::IgnoreTerrainLod;
pub use physics::{Gravity, GravityMember, GravityPlugin, Velocity};
pub use plugin::{CloudQuality, PlanetPlugin, SkySettings, Starfield, SurfaceLight};
pub use site::{MapHit, SurfaceSite};

/// Common types for spherical worlds. Import this alongside Bevy's prelude.
/// The generator's [`crate::World`] is available here as `PlanetWorld`.
pub mod prelude {
    pub use crate::{
        AtmosphereHeight, Body, BodyKind, CanopyMask, CelestialBody, CloudAltitudes, CloudQuality,
        CollisionTile, ContactError, ContactPatch, Deformation, Gravity, GravityMember,
        GravityPlugin, GroundIndex, GroundSeat, IgnoreTerrainLod, Impact, LodSettings, MapHit,
        OrientedFootprint, PlanetPhysics, PlanetPlugin, Preset, Profile, PropDetail, PropPalette,
        PropPresentation, ResolvedAtmosphere, SkySettings, Starfield, SurfaceLight, SurfaceProbe,
        SurfaceQuery, SurfaceSampler, SurfaceSite, Terrain, TerrainHit, TerrainLod,
        TerrainRefinement, TerrainRevision, Tread, UprightFootprint, Velocity,
        World as PlanetWorld,
    };
}

use bevy::prelude::*;

/// The kind of body to generate and the settings that determine its appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyKind {
    /// Terrain, atmosphere, water and weather.
    Planet(World),
    /// Rocky surface with seeded impacts and no ocean.
    Moon(World),
    /// Luminous star with a corona.
    Sun(Star),
}

/// A star's temperature determines its color. Increase its activity to add sunspots.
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

/// The root entity's description of a planet, moon or star.
///
/// Attach your own components to this entity. [`PlanetPlugin`] can replace
/// the meshes beneath it when you edit the terrain, leaving your components
/// and any children you added in place.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
#[require(Transform, Visibility)]
pub struct CelestialBody {
    /// Generation recipe for this body.
    pub kind: BodyKind,
    /// Radius in scene units before terrain displacement or transform scaling.
    pub radius: f32,
    /// Nonnegative mass in game units. Used for gravity and tidal ratios.
    pub mass: f32,
    /// Base icosphere subdivisions per edge. The default is 96.
    pub subdivisions: u16,
}
impl CelestialBody {
    /// Describe a body with a custom planet, moon or star configuration.
    ///
    /// # Panics
    ///
    /// Panics if the radius or mass is nonfinite, the radius is zero or
    /// negative, or the mass is negative.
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
