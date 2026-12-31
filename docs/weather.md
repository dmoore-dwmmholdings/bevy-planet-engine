# Light and weather

Follow a cloud as it crosses the coast. From orbit you can see the whole storm turn. Lower the camera and you can pick out the shadows of individual clouds moving over the water. Both views use the same weather at the same point in time.

To read the conditions at a location, start with [the weather query](#runtime-weather). To adjust how high the clouds sit over the landscape, see [planetary cloud layers](#planetary-cloud-layers). The engine resolves physical heights in meters. Cloud placement uses fractions of the resolved atmosphere.

## Atmosphere height

Every preset starts in automatic mode. Inspect `world.atmosphere().height_m` for the ceiling and `world.atmosphere().cloud_layers` for nominal deck boundaries above mean sea level.

```rust
use bevy_planet_engine::{AtmosphereHeight, World};

let mut world = World::default();
world.profile.physics.radius_m = 6_371_000.;
world.profile.physics.gravity_m_s2 = None; // derive from physical radius
let automatic = world.atmosphere();
world.profile.atmosphere_height = AtmosphereHeight::Explicit { height_m: 15_000. };
assert_eq!(world.atmosphere().height_m, 15_000.);
world.profile.atmosphere_height = AtmosphereHeight::Automatic;
assert_eq!(world.atmosphere(), automatic);
```

Automatic mode assumes a sphere of mean density 5,514 kg/m³. Surface gravity is `4πGρR/3` unless you supply a positive override in m/s². The ocean shares this acceleration. Scene transforms, orbital mass and the biome temperature slider do not change it.

The starting estimate is six [scale heights](https://astro.unl.edu/naap/scaleheight/sh_sphericalcow.html) for dry air at 288 K, or `D = 6 × 287.05 × 288 / g` meters. On small worlds, that estimate can exceed the planet radius many times over. Above `T = 0.02 × radius_m`, the game uses `T × (1 + ln(D/T))` to keep the shell playable. This gives about 16.8 km at the default 100 km radius and about 50.5 km at Earth radius. This is a rendering convention. It does not simulate atmospheric escape.

Explicit mode bypasses compression. Zero, negative and nonfinite heights give an airless world with no atmospheric scattering, clouds or precipitation. Density zero by itself still permits clouds. Both modes distribute six effective scale heights across the shell. The renderer converts meters into local planet radii and scales extinction with the path length so the density control remains independent. A height edit reuses the surface and river bake.

To migrate an existing recipe, move radius and gravity from `profile.water` to `profile.physics`, wrapping fixed gravity in `Some(...)`. Divide the old radius-relative cloud base by 0.07 to get its new fraction. For the original shell geometry, explicitly set the height to 7% of the physical radius.

When constructing a `Profile` directly, set both `physics` and `atmosphere_height` or use `..Default::default()`. Use `world.weather(seconds)` to populate the new `WeatherFrame` fields `air`, `decks` and `tops`. For spherical terrain caches use `same_surface` to include river carving. Custom shaders should read river flow from the mesh. Material binding 11 now carries canopy coverage and terrain marks.

Sebastian Lague’s [Atmosphere](https://gridvids.com/sebastian-lague/coding-adventure-atmosphere) and [Clouds](https://gridvids.com/sebastian-lague/coding-adventure-clouds) episodes provided the starting references for the rendering techniques below.

## Light paths

[Sean O’Neil’s GPU Gems chapter](https://developer.nvidia.com/gpugems/gpugems2/part-ii-shading-lighting-and-shadows/chapter-16-accurate-atmospheric-scattering) describes attenuation along the paths from the light to a sample and from the sample to the camera. [Nishita et al. (1993)](https://www-graphics.stanford.edu/courses/cs348c-95-fall/reader/display/) is the earlier Earth-from-space reference. The [archived paper link](https://web.archive.org/web/20240828183804/http://nishitalab.org/user/nis/cdrom/sig93_nis.pdf) was unavailable during implementation.

The shader intersects the view ray with the shell at `world.atmosphere().outer_radius`, clips it to the observer and stops at the actual terrain fragment or the far shell. Both paths call the same integrator. Each step estimates how much sunlight reaches that position through two exponential density profiles, using five additional samples concentrated toward the start of the light ray. The planet blocks light below the local horizon. The view ray accumulates radiance front to back and attenuates everything behind each step.

The molecular contribution has a Rayleigh phase function. A shorter aerosol layer has a forward-scattering Henyey–Greenstein lobe. RGB coefficients derive from the selected sky swatch. This preserves alien palettes and allows low-angle sunlight to lose the most strongly scattered colors. The coefficients, scale heights and exposure are artistic. See the [discussion of human color perception](https://physics.stackexchange.com/questions/28895/why-is-the-sky-not-purple) and [scattering overview](https://en.wikipedia.org/wiki/Scattering) for background.

## Cloud research

- [Schneider and Vos, SIGGRAPH 2015](https://d3d3g8mu99pzk9.cloudfront.net/AndrewSchneider/The-Real-time-Volumetric-Cloudscapes-of-Horizon-Zero-Dawn.pdf) describe separate weather signals for coverage, type and precipitation, plus noise at multiple scales. [Nubis (2017)](https://www.guerrilla-games.com/read/nubis-authoring-real-time-volumetric-cloudscapes-with-the-decima-engine) develops the weather and noise techniques further.
- [Real-Time Volumetric Rendering](https://patapom.com/topics/Revision2013/Revision%202013%20-%20Real-time%20Volumetric%20Rendering%20Course%20Notes.pdf) explains how to integrate light and extinction in a participating medium. The [GameDev.net discussion](https://www.gamedev.net/forums/topic/680832-horizonzero-dawn-cloud-system/) illustrates practical coverage and mapping choices. The linked [DiVA thesis](https://www.diva-portal.org/smash/get/diva2:1223894/FULLTEXT01.pdf) was inaccessible during the research.
- [Stormscapes (2020)](https://research.google/pubs/stormscapes-simulating-cloud-dynamics-in-the-now/) models convective cloud formation and storms using atmospheric simulation. This engine takes a cheaper procedural approach for many planets on screen and reproducible seeking in the tour.

- Webanck et al., [Procedural Cloudscapes](https://perso.liris.cnrs.fr/eric.galin/Articles/2018-cloudscapes.pdf) (Eurographics 2018), §4, separate large-scale coverage from the shape of each cloud type. The shader uses independent advected fields and vertical profiles. It omits the paper's keyframe transport solver.
- Goswami and Neyret, [Real-time Landscape-size Convective Clouds Simulation and Rendering](https://diglib.eg.org/server/api/core/bitstreams/4fcb4dc8-93d3-4bfe-bf50-ee9857590a76/content) (VRIPHYS 2017), discuss controlling condensation height and cloud tops. The game uses procedural lift and storm intensity in place of their air parcel simulation.
- The [WMO International Cloud Atlas](https://cloudatlas.wmo.int/en/some-useful-concepts-levels.html) describes low, middle and high clouds and vertically developing exceptions. The game uses the relative ordering and allows storm towers to cross levels. The deck boundaries below scale with the resolved atmosphere.

## Runtime weather

Four pressure systems move around each planet. The seed determines where they start and how quickly they change. Wind carries them east or west, while the planet's moisture and cloud settings influence how strong they can grow. Rain is heaviest in a ring around each storm's calm center.

Call `world.weather(seconds)` once for the time you want, then use `sample(direction)` at as many locations as you need. Jumping back to the same time reproduces the same forecast. Storm strength and precipitation both range from 0 to 1.

The precipitation value describes the surrounding region, so it's useful for fading in rain sounds or darkening wet ground. The shader adds finer variations to individual rain shafts. Hiding clouds in `SkySettings` leaves the forecast available.

```rust
use bevy::prelude::*;
use bevy_planet_engine::Preset;

let mut world = Preset::Lagoon.world(42);
world.profile.weather.storms = 1.3;
let seconds = 36.0;
let frame = world.weather(seconds);
let local = Dir3::new(Vec3::new(-0.3, 0.2, 1.0)).unwrap();
let conditions = frame.sample(local);

// Reverse wind and advance weather at double speed from this instant.
world.profile.weather.set_rates(seconds, 2.0, -1.0);
```

With the plugin, set the edited world back on the root's `BodyKind::Planet`. Use the same `SkySettings.seconds` clock that the material samples. Set `SkySettings.animate = false` and supply your own seconds to seek or pause the whole sky. Setting only the weather speed to zero preserves the current cloud field through `set_rates` and leaves ocean animation running. Changing the rates directly in the settings instead recomputes from the original epoch.

## Volume rendering

The renderer generates one shared 64³ repeating RGBA texture with two bands of gradient noise and two scales of inverted cellular distance. Sampling the 3D volume in local space avoids a seam at the antimeridian. Wind and the four weather systems move those coordinates. Coverage, temperature and lift vary the cloud base and top. A higher-frequency layer erodes the edges near the observer.

## Planetary cloud layers

| Type | Altitude as a share of atmospheric height | Motion and shape |
| --- | --- | --- |
| Stratus, cumulus | Default bases 34–39%, ordinary tops up to 60% | Stable areas form shallower sheets. Higher lift produces rounded, eroded towers. |
| Cumulonimbus | Storms lower the base by up to 2.1% of shell height and reach 79% | Rising columns follow the rotating storm field and may send down rain shafts. |
| Altocumulus | 61–76% | Patches of smaller cloudlets travel at 1.44 times the baseline drift. |
| Cirrus | 80–96% | Thin streaks of ice travel at 2.08 times the baseline drift with latitude-dependent shear. |

The earlier fair-weather base was 0.012–0.016. Sampling 32,768 approximately uniform directions on seed 42's temperate planet gave a 95th percentile surface elevation of 0.0187, so clouds could cut through the terrain. Each planet now stores a 256² octahedral map of the highest base-mesh vertices, padded by one texel. Cloud extinction fades to zero at 5.7% of shell height above mapped relief and reaches full strength at 12.9%. The map stays fixed across LOD changes. It approximates very fine peaks. Rain is allowed below the clearance zone.

Set `world.profile.weather.cloud_layers` to a `Vec3` of low, middle and high density multipliers (0–2, default 1). `cloud_base` adjusts the low deck from 18/70 to 29/70 of the shell height (default 24/70). The low deck drives the rain signal. The standalone viewer accepts the same values from the command line.

```sh
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 85 --time 36
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 85 --time 36 --low-clouds 0 --mid-clouds 0 --high-clouds 1
cargo run --locked -- --planet --cloud-base 0.39 --mid-clouds 0.6
```

All three levels participate in lighting, water reflections and surface shadows. With `PlanetPlugin`, the default `CloudQuality::Full` uses 24–84 view samples and six samples along the sun ray for cloud and ground shadows. Insert `CloudQuality::Fast` for ten view samples, approximate interior lighting from local density and one ground shadow sample per enabled layer. Thin clouds can appear grainier in Fast mode. Setting `SkySettings.clouds` to `false` overrides either quality and uses 14 clear-air samples.

Compare the same camera sweep with `cargo run --example planet_benchmark -- --clouds` and `cargo run --example planet_benchmark -- --fast-clouds`.

These layers apply to spherical planets in the viewer, sandbox and cinematic tour. The flat and side-view plugins have separate sky shaders.

This is a procedural model. It does not solve atmospheric fluid dynamics or accumulate rainfall. Cloud self-shadowing and diffuse fill approximate multiple scattering. Sample limits can produce grain around thin clouds near the horizon. Dense cloud views cost more GPU time. In the viewer, **C** switches to the clear-air path.
