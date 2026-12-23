# Rivers, waves and tides

The shoreline changes on several timescales. A crest passes in seconds, the tide moves the waterline as the moon travels overhead, and rain upstream feeds rivers that empty into the sea. You can [sample the ocean](#scale-and-sampling) or [follow a river downstream](#drainage-and-water-balance) without rendering either one.

## Research and implementation

| Paper | What the engine uses |
| --- | --- |
| Barnes, Lehman & Mulla, [Priority-Flood](https://arxiv.org/abs/1511.04463) (2014) | Start at ocean outlets and fill closed depressions to their spill heights. Use the order of the flood to break ties on flat terrain. |
| [The generalized Nash model for river flow routing](https://www.sciencedirect.com/science/article/abs/pii/S0022169415007386) (2015) and [mizuRoute v1](https://www.usgs.gov/publications/mizuroute-version-1-a-river-network-routing-tool-a-continental-domain-water-resources) (2016) | Treat river segments as linked reservoirs. Combine runoff from the local drainage area with incoming discharge from tributaries. |
| Hinsinger, Neyret & Cani, [Interactive Animation of Ocean Waves](https://evasion.inrialpes.fr/Publications/2002/HNC02/wavesSCA.pdf) (2002) | Sample the wind spectrum at multiple frequencies. Assign each mode a wavelength and a phase speed. |
| Bruneton, Neyret & Holzschuch, [Real-time Realistic Ocean Lighting](https://morpho.inrialpes.fr/Publications/2010/BNH10/article.pdf) (2010) | Resolve longer waves with vertex displacement and shorter visible waves with normals. Fade subpixel frequencies to limit aliasing. |
| Daher et al., [Long-Term Earth-Moon Evolution With High-Level Orbit and Ocean Tide Models](https://doi.org/10.1029/2021JE006875) (2021), section 3 | Add the degree-two contribution from each attracting body in a planet-local tensor. See also the [equilibrium tide derivation](https://courses.seas.harvard.edu/climate/eli/Courses/EPS131/Sources/more/Tides/equilibrium-tides.pdf). |

## Scale and sampling

Set the physical size of the ocean with `world.profile.water.radius_m`. The demo planet has a radius of 100 km, a surface gravity of 9.81 m/s² and a reference wind speed of 10 m/s. You can change each independently.

Try setting the radius to 6,371,000 m, about the size of Earth. A wave that's 50 m long now covers a much smaller fraction of the globe. From the same orbital view it may occupy less than one pixel. Scaling the planet's Bevy transform leaves those physical measurements alone.

The 64 wave modes span 0.62 to 8 times the peak angular frequency of a Pierson–Moskowitz spectrum. The peak frequency in cycles per second is 0.13 g/U, where U is the reference wind times the magnitude of the weather wind multiplier. Each mode uses deep-water dispersion ω² = gk. Its local phase follows signed great-circle distance, and its amplitude comes from integrating a logarithmic frequency bin. Successive frequencies sample different directions around the prevailing wind, with a wider spread for short waves. The world seed determines the phases and directions. Wave phases advance in real seconds. Wind below 0.5 m/s turns the wind sea off. The model assumes fully developed wind waves and omits refraction, bathymetric shoaling and a breaking-wave solver. Foam is a visual approximation.

The shader filters each wave along its projected direction. Subpixel waves widen the sun's reflection while larger waves still tilt the surface. Wind-driven ripples and foam use warped 3D coordinates tied to the planet. Whitecaps depend on the compression of overlapping waves. Breaking surf fades with depth, and the wet strip of sand follows the waterline.

A Fresnel term blends sky reflections with light from the water and submerged terrain. The shallow-water color depends on optical depth and a procedural seabed. Reflections use a sky gradient, a sun highlight and a sample of the cloud layer along the reflected ray. They omit mountains, boats and other scene geometry.

For a perturber of mass ratio m at distance d in planet radii, the equilibrium height is R m (3 cos² θ − 1) / (2 d³). The plugin uses current transforms and mass ratios of moons and suns. Body masses are in the same game units and the primary must have positive mass. The per-body axial contribution is capped at 4 m before applying the tidal gain to keep the demo's compressed orbits usable. The viewer uses a four-minute moon orbit and a distant solar source. Basin resonance, phase lags and tidal currents are outside this approximation.

```rust
use bevy::prelude::*;
use bevy_planet_engine::World;

let mut world = World::default();
world.profile.water.wind_m_s = 12.0;
let mut ocean = world.ocean(18.0);
ocean.add_tide(Vec3::X * 60.3, 0.0123);
let water = ocean.sample(Dir3::Z);
let surface_radius = 1.0 + water.elevation_m() / ocean.scale.x;
```

The sample gives you the water height in meters, its radial velocity in m/s and the local surface normal. To match the renderer, supply the same tide sources in the planet's coordinate system. Check `SurfaceSite::depth` separately because the wave calculation extends across dry land.

Terrain queries and colliders use mean sea level. The full wave sum can also differ slightly from the image because the shader filters out waves too small to see.

## Drainage and water balance

A fixed 92,162-vertex icosphere samples the same terrain function as the visible globe. Camera refinement leaves this network intact. Ocean vertices seed the priority queue. Each land sample drains to an earlier neighbor. Catchments with at least ten samples contribute channel segments. Smaller upstream catchments feed those segments as local runoff. Small coastal catchments with no modeled channel are omitted. A world with no ocean outlets has no modeled rivers.

A reach of length L and speed v stores volume S with residence time τ = L/v. For incoming rate I during one step, the solution is S′ = S exp(−Δt/τ) + I τ (1 − exp(−Δt/τ)). Outflow volume equals old storage plus input minus new storage. The solver transfers it to the downstream neighbor or counts it at the ocean boundary. Base runoff depends on moisture. The [storm field](weather.md) adds rainfall that varies in space and time.

The demo routes 75 hydrological seconds per quarter second of playback so runoff responds within a play session. A backward seek or jump over 60 seconds restarts from steady base flow with up to 60 seconds of replay. The shader accumulates travel time along the rounded channel centerline, starting at the mouth. Adding elapsed time to that coordinate carries surface detail downstream at the local modeled speed, even where adjacent reaches differ in speed. The two sides of a junction agree on arrival time. Source channels taper upstream and widen toward the receiving channel. Wet banks, shallow margins and ripples vary with local width, speed and bed texture. Channel widths are stylized for readability. Routing follows the depression-filled drainage graph. Fine terrain can rise across a rendered channel. The renderer shades water onto the ground and does not excavate beds, model lake volumes, flood adjacent land or feed the outflow back into mean sea level.

```rust
use bevy_planet_engine::{RiverNetwork, World};

let world = World::default();
let mut rivers = RiverNetwork::new(world);
let budget = rivers.step(world, &world.weather(12.0), 75.0);
let stored_m3 = rivers.storage_m3();
```

In an existing scene query `Rivers` on a planet's surface child. Its `network()` becomes available after background generation. Each reach exposes local endpoints, its receiver, storage, discharge and speed. Rebuild a standalone network when changing the terrain or physical radius.

## Repeat the visual checks

[![Wind ripples, cloud shadows and shallows around a coastal island](water-island.png)](water-island.png)

```sh
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 72 --time 36 --capture island.png
```

For the same coastline with a calm surface, add `--sea-wind 0`. To compare foam coverage, try `--sea-wind 16`.

```sh
cargo run --locked -- --river --clear --altitude 0.009 --time 0 --capture river.png
cargo run --locked -- --river --clear --altitude 0.009 --time 2 --capture later.png
cargo run --locked -- --planet --yaw -36 --tilt 83 --altitude 0.009 --sea-wind 0 --tides 5 --time 0 --clear --capture coast.png
cargo run --locked -- --planet --yaw -36 --tilt 83 --altitude 0.009 --sea-wind 0 --tides 5 --time 60 --clear --capture later-coast.png
```

On seed 42 both river frames selected the same channel at 40.59 m³/s. At 1440 × 900, with wind waves off and tides amplified fivefold, the land-water transition moved by 2–5 pixels across five sampled columns in the coast pair. Those shifts depend on the terrain and camera. At the normal 1× gain the effect can be subtle.
