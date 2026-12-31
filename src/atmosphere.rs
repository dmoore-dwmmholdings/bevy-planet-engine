//! Physical planet dimensions are independent of scene transforms and orbital game units.
use crate::World;

/// Shared by the atmosphere, ocean, terrain and hydrology.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanetPhysics {
    /// Mean sea-level radius in meters (20 km to 20,000 km).
    pub radius_m: f32,
    /// Optional acceleration in m/s² (0.01–1,000). None assumes uniform rock at 5,514 kg/m³.
    pub gravity_m_s2: Option<f32>,
}

impl Default for PlanetPhysics {
    fn default() -> Self {
        Self {
            radius_m: 100_000.,
            gravity_m_s2: None,
        }
    }
}

impl PlanetPhysics {
    /// Effective radius within the supported physical range.
    pub fn radius(self) -> f32 {
        if self.radius_m.is_finite() {
            self.radius_m.clamp(20_000., 20_000_000.)
        } else {
            Self::default().radius_m
        }
    }

    /// Surface acceleration from GM/R² with M = 4πρR³/3, unless overridden.
    pub fn gravity(self) -> f32 {
        self.gravity_m_s2
            .filter(|g| g.is_finite() && *g > 0.)
            .map(|g| g.clamp(0.01, 1000.))
            .unwrap_or_else(|| {
                (4. * std::f32::consts::PI / 3.) * 6.67430e-11 * 5514. * self.radius()
            })
    }
}

/// Vertical extent above mean sea level.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum AtmosphereHeight {
    /// Six dry-air scale heights with compression on small worlds.
    #[default]
    Automatic,
    /// Zero disables atmospheric scattering, clouds and precipitation.
    Explicit {
        /// Distance above mean sea level, in meters.
        height_m: f32,
    },
}

/// Nominal cloud boundaries above sea level, in meters. Local weather varies within them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudAltitudes {
    /// Nominal low deck base.
    pub low_base_m: f32,
    /// Fair-weather ceiling.
    pub low_top_m: f32,
    /// Maximum storm tower height.
    pub storm_top_m: f32,
    /// Middle deck bounds.
    pub middle_m: [f32; 2],
    /// High deck bounds.
    pub high_m: [f32; 2],
}

/// Resolved physical and rendering dimensions for a single planet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedAtmosphere {
    /// Total shell thickness above mean sea level.
    pub height_m: f32,
    /// Effective molecular density e-folding distance in meters.
    pub scale_height_m: f32,
    /// Thickness in planet radii.
    pub height_radii: f32,
    /// Shell radius in units of the planet radius.
    pub outer_radius: f32,
    /// Cloud boundaries for this atmosphere.
    pub cloud_layers: CloudAltitudes,
}

impl World {
    /// Resolve the physical atmosphere once for all views of this world.
    pub fn atmosphere(&self) -> ResolvedAtmosphere {
        let physics = self.profile.physics;
        let radius = physics.radius();
        let height_m = match self.profile.atmosphere_height {
            AtmosphereHeight::Automatic => {
                // Isothermal dry air at 288 K. Constant surface gravity ceases to be
                // a useful approximation for very deep shells. Compress that range
                // logarithmically to keep small game worlds playable.
                let ideal = 6. * 287.05 * 288. / physics.gravity();
                let threshold = 0.02 * radius;
                if ideal <= threshold {
                    ideal
                } else {
                    threshold * (1. + (ideal / threshold).ln())
                }
            }
            AtmosphereHeight::Explicit { height_m } if height_m.is_finite() => height_m.max(0.),
            AtmosphereHeight::Explicit { .. } => 0.,
        };
        let height_radii = height_m / radius;
        let unit = height_m / 70.;
        ResolvedAtmosphere {
            height_m,
            scale_height_m: height_m / 6.,
            height_radii,
            outer_radius: 1. + height_radii,
            cloud_layers: CloudAltitudes {
                low_base_m: self.profile.weather.cloud_base.clamp(18. / 70., 29. / 70.) * height_m,
                low_top_m: 42. * unit,
                storm_top_m: 55. * unit,
                middle_m: [43. * unit, 53. * unit],
                high_m: [56. * unit, 67. * unit],
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Conditions, Preset};
    use bevy::prelude::Dir3;

    #[test]
    fn cache_identity_uses_the_same_effective_radius_as_physics() {
        let fingerprint = |w: &World| {
            crate::scatter::PopulationRecipe::new(w, crate::Body::Planet, 1, 1., &[], 0)
                .fingerprint()
        };
        for raw in [f32::NAN, f32::INFINITY, 100., 50_000_000.] {
            let mut world = World::default();
            world.profile.physics.radius_m = raw;
            let mut resolved = world;
            resolved.profile.physics.radius_m = world.profile.physics.radius();
            assert!(world.same_surface(&world));
            assert!(world.same_surface(&resolved));
            assert_eq!(world.planet_cache_name(8), resolved.planet_cache_name(8));
            assert_eq!(fingerprint(&world), fingerprint(&resolved));
        }
    }

    #[test]
    fn all_presets_derive_gravity_and_height() {
        for preset in Preset::ALL {
            let mut world = preset.world(42);
            assert_eq!(world.profile.atmosphere_height, AtmosphereHeight::Automatic);
            assert_eq!(world.profile.physics.gravity_m_s2, None);
            let small = world.atmosphere();
            assert!(small.height_radii > 0. && small.height_radii < 1.);
            world.profile.physics.radius_m = 6_371_000.;
            let earth = world.atmosphere();
            assert!((world.profile.physics.gravity() - 9.82).abs() < 0.02);
            assert!((earth.scale_height_m - 8420.).abs() < 30.);
            assert!(earth.height_radii < small.height_radii);
            world.profile.physics.gravity_m_s2 = Some(20.);
            assert!(world.atmosphere().height_m < earth.height_m);
            assert_eq!(world.ocean(0.).scale.w, 20.);
        }
    }

    #[test]
    fn explicit_meters_drive_clouds_without_changing_the_surface_or_storm_tracks() {
        let mut world = World::default();
        let original = world;
        world.profile.atmosphere_height = AtmosphereHeight::Explicit { height_m: 14_000. };
        world.profile.physics.gravity_m_s2 = Some(3.);
        assert!(world.same_surface(&original));
        assert_eq!(world.weather(36.).systems, original.weather(36.).systems);
        for radius in [20_000., 100_000., 6_371_000., 20_000_000.] {
            world.profile.physics.radius_m = radius;
            let a = world.atmosphere();
            let f = world.weather(36.);
            assert_eq!(a.height_m, 14_000.);
            assert_eq!(a.outer_radius, 1. + 14_000. / radius);
            assert_eq!(a.outer_radius, f.air.y);
            assert!((f.layers.w * radius - 4800.).abs() < 0.01);
            for (h, expected) in f
                .tops
                .to_array()
                .into_iter()
                .chain(f.decks.to_array())
                .zip([8400., 11000., 8600., 10600., 11200., 13400.])
            {
                assert!((h * radius - expected).abs() < 0.01);
            }
        }
    }

    #[test]
    fn no_air_disables_weather_even_with_storms_enabled() {
        let mut world = World::default();
        for height_m in [0., -10., f32::NAN, f32::INFINITY] {
            world.profile.atmosphere_height = AtmosphereHeight::Explicit { height_m };
            assert_eq!(world.atmosphere().outer_radius, 1.);
            let f = world.weather(30.);
            assert_eq!(f.state.w, 0.);
            assert_eq!(f.sample(Dir3::X), Conditions::default());
            assert!(f.systems.iter().all(|s| s.w == 0.));
        }
    }
}
