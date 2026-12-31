//! Art direction and climate are independent of terrain sampling.
use super::World;

/// Large-scale landform generator, independent of the biome palette.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Terrain {
    /// Continental plates with coastal plains and mountain belts.
    #[default]
    Continents,
    /// Wind-carved sand ridges.
    Dunes,
    /// Glaciated valleys and ice relief.
    Glaciers,
    /// Volcanic cones with depressed summits.
    Calderas,
    /// Narrow ridges and steep peaks.
    Spires,
    /// Scattered low island chains.
    Islands,
}
impl Terrain {
    /// All six landforms in the order used by the material shader.
    pub const ALL: [Self; 6] = [
        Self::Continents,
        Self::Dunes,
        Self::Glaciers,
        Self::Calderas,
        Self::Spires,
        Self::Islands,
    ];
}

/// Coordinated climate, terrain and palette recipes. See [`Self::world`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Preset {
    /// Earthlike oceans, forests and mountains.
    #[default]
    Temperate,
    /// Dry dunes under a warm sky.
    Desert,
    /// Glaciers and snow-covered highlands.
    Frozen,
    /// Dark rock with molten lowlands.
    Volcanic,
    /// Purple vegetation, steep spires and a pink atmosphere.
    Fungal,
    /// Shallow seas and island chains.
    Lagoon,
}

/// The terrain, climate and appearance of a [`World`].
///
/// Start with [`Preset::world`] and change the settings you care about.
/// For example, switching just the palette gives the Lagoon islands the
/// colors of a frozen coast without moving the shoreline.
///
/// ```
/// use bevy_planet_engine::{Preset, Terrain};
///
/// let mut world = Preset::Lagoon.world(42);
/// world.profile.palette = Preset::Frozen;
/// assert_eq!(world.profile.terrain, Terrain::Islands);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Profile {
    /// The landforms to generate, such as islands, dunes or volcanic cones.
    pub terrain: Terrain,
    /// Colors for water, shore, vegetation, rock and ice. See [`Preset::colors`].
    pub palette: Preset,
    /// Scales the height of mountains and the depth of basins. The default is 1.
    pub relief: f32,
    /// Higher values pack smaller landforms into the same area.
    pub frequency: f32,
    /// Climate offset. Higher values raise the snow line.
    pub temperature: f32,
    /// Humidity offset. Higher values favor vegetation and stronger storms.
    pub moisture: f32,
    /// Sky color packed as sRGB, for example `0x5eafff` for a blue sky.
    pub sky: u32,
    /// Scales atmospheric scattering. Zero removes the haze while keeping the clouds.
    pub density: f32,
    /// Overall cloud cover, from 0 to 2. Set to zero to clear all three layers.
    pub clouds: f32,
    /// Wind, storm intensity, haze and the density of each cloud layer.
    pub weather: crate::WeatherSettings,
    /// Physical dimensions and optional surface gravity override.
    pub physics: crate::PlanetPhysics,
    /// Automatic unless explicitly set in meters.
    pub atmosphere_height: crate::AtmosphereHeight,
    /// Sea wind, tides and river runoff.
    pub water: crate::WaterSettings,
    /// Strength of fine surface features such as sand ripples and ice cracks.
    pub roughness: f32,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            terrain: Terrain::Continents,
            palette: Preset::Temperate,
            relief: 1.0,
            frequency: 1.0,
            temperature: 0.0,
            moisture: 0.0,
            sky: 0x5eafff,
            density: 1.0,
            clouds: 1.0,
            physics: Default::default(),
            atmosphere_height: Default::default(),
            weather: Default::default(),
            water: Default::default(),
            roughness: 1.0,
        }
    }
}

impl Preset {
    /// The six starting worlds, in palette order.
    pub const ALL: [Self; 6] = [
        Self::Temperate,
        Self::Desert,
        Self::Frozen,
        Self::Volcanic,
        Self::Fungal,
        Self::Lagoon,
    ];
    /// Deep water, shallows, shore, dry land, grassland, forest, rock, ice.
    pub fn colors(self) -> [u32; 8] {
        match self {
            Self::Temperate => [
                0x082e54, 0x239f9a, 0xd6b985, 0xcc9557, 0x739143, 0x1c5637, 0x796c64, 0xf4faff,
            ],
            Self::Desert => [
                0x242641, 0x3da696, 0xffdaa0, 0xe99555, 0xc46132, 0x703229, 0x733725, 0xffe2bd,
            ],
            Self::Frozen => [
                0x061833, 0x087da0, 0xa1edff, 0x7182bc, 0x8fd4ea, 0x356080, 0x465978, 0xd2f7ff,
            ],
            Self::Volcanic => [
                0x9f1603, 0xff9309, 0xf65c13, 0x683127, 0x3c3032, 0x1e1429, 0x393643, 0x8c807a,
            ],
            Self::Fungal => [
                0x110c43, 0x20edce, 0xf6a3db, 0xfc6674, 0xac3de1, 0x41127d, 0x472751, 0xffcdfa,
            ],
            Self::Lagoon => [
                0x081662, 0x00dec0, 0xfdda98, 0xebbd63, 0x99d138, 0x096d4c, 0x435363, 0xb8faff,
            ],
        }
    }
    /// Create a seeded world whose profile and sea level match this preset.
    pub fn world(self, seed: u32) -> World {
        use Terrain::*;
        let (terrain, sea, frequency, relief, temperature, moisture, sky, density, clouds) =
            match self {
                Self::Temperate => (Continents, 0.002, 1.0, 1.0, 0.0, 0.0, 0x5eafff, 1.0, 1.0),
                Self::Desert => (Dunes, -0.012, 0.85, 0.88, 0.42, -0.42, 0xff9a48, 0.86, 0.15),
                Self::Frozen => (
                    Glaciers, -0.003, 1.3, 0.76, -0.39, 0.14, 0x91f6ff, 0.86, 0.26,
                ),
                Self::Volcanic => (
                    Calderas, -0.006, 1.2, 1.12, 0.6, -0.15, 0xff512c, 1.24, 0.28,
                ),
                Self::Fungal => (Spires, -0.002, 1.14, 1.18, 0.14, 0.12, 0xe457ff, 1.48, 0.42),
                Self::Lagoon => (Islands, 0.005, 2.0, 0.78, 0.27, 0.24, 0x39ffd3, 1.08, 0.66),
            };
        World {
            seed,
            sea_level: sea,
            profile: Profile {
                terrain,
                palette: self,
                frequency,
                relief,
                temperature,
                moisture,
                sky,
                density,
                clouds,
                physics: Default::default(),
                atmosphere_height: Default::default(),
                water: crate::WaterSettings {
                    runoff: match self {
                        Self::Desert => 0.12,
                        Self::Volcanic => 0.,
                        Self::Frozen => 0.25,
                        _ => 1.,
                    },
                    ..Default::default()
                },
                weather: crate::WeatherSettings {
                    haze: match self {
                        Self::Desert => 1.8,
                        Self::Volcanic => 2.5,
                        Self::Frozen => 0.5,
                        _ => 1.,
                    },
                    storms: match self {
                        Self::Desert | Self::Volcanic => 0.,
                        Self::Lagoon => 1.35,
                        _ => 1.,
                    },
                    ..Default::default()
                },
                roughness: 1.0,
            },
            ..World::default()
        }
    }
}

impl World {
    /// Whether the spherical surface, including its river corridors, can be reused.
    pub fn same_surface(&self, other: &Self) -> bool {
        self.same_landscape(other)
            && self.profile.moisture == other.profile.moisture
            && self.profile.water.runoff == other.profile.water.runoff
            && self.profile.physics.radius() == other.profile.physics.radius()
    }

    /// Compare the underlying terrain before river carving. For spherical
    /// meshes and their LOD caches use [`Self::same_surface`].
    pub fn same_landscape(&self, other: &Self) -> bool {
        let key = |w: &Self| {
            (
                w.seed,
                w.sea_level,
                w.profile.terrain,
                w.profile.frequency,
                w.profile.relief,
                w.profile.roughness,
            )
        };
        key(self) == key(other)
    }
}
