# Rivers, waves and tides

The shoreline changes on several timescales. A crest passes in seconds, the tide moves the waterline as the moon travels overhead, and surface detail travels down the baked river network. You can [sample the ocean](#scale-and-sampling) or [follow a river downstream](#drainage-and-water-balance) without rendering either one.

## Research and implementation

| Paper | What the engine uses |
| --- | --- |
| Barnes, Lehman & Mulla, [Priority-Flood](https://arxiv.org/abs/1511.04463) (2014) | Start at ocean outlets and fill closed depressions to their spill heights. Use the order of the flood to break ties on flat terrain. |
| [The generalized Nash model for river flow routing](https://www.sciencedirect.com/science/article/abs/pii/S0022169415007386) (2015) and [mizuRoute v1](https://www.usgs.gov/publications/mizuroute-version-1-a-river-network-routing-tool-a-continental-domain-water-resources) (2016) | Treat river segments as linked reservoirs. Combine runoff from the local drainage area with incoming discharge from tributaries. |
| Hinsinger, Neyret & Cani, [Interactive Animation of Ocean Waves](https://evasion.inrialpes.fr/Publications/2002/HNC02/wavesSCA.pdf) (2002) | Sample the wind spectrum at multiple frequencies. Assign each mode a wavelength and a phase speed. |
| Bruneton, Neyret & Holzschuch, [Real-time Realistic Ocean Lighting](https://morpho.inrialpes.fr/Publications/2010/BNH10/article.pdf) (2010) | Resolve longer waves with vertex displacement and shorter visible waves with normals. Fade subpixel frequencies to limit aliasing. |
| Daher et al., [Long-Term Earth-Moon Evolution With High-Level Orbit and Ocean Tide Models](https://doi.org/10.1029/2021JE006875) (2021), section 3 | Add the degree-two contribution from each attracting body in a planet-local tensor. See also the [equilibrium tide derivation](https://courses.seas.harvard.edu/climate/eli/Courses/EPS131/Sources/more/Tides/equilibrium-tides.pdf). |

## Scale and sampling

Set the physical size of the ocean with `world.profile.physics.radius_m`. The demo planet has a radius of 100 km, a derived surface gravity of about 0.154 m/s² and a reference wind speed of 10 m/s. Set `world.profile.physics.gravity_m_s2 = Some(9.81)` for Earth-like gravity at any radius. This also changes the [automatic atmosphere](weather.md#atmosphere-height).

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

Planet generation samples raw terrain at 368,642 points on an icosphere. A priority queue starts at the ocean and routes each inland point to a neighbor that already has a drainage path. On an oceanless world, selected enclosed depressions can act as terminal lakes. Moisture-weighted runoff accumulates downstream. A channel starts where the accumulated runoff passes a threshold.

The generator probes across valleys, bends the paths toward low ground and cuts descending beds through local rises. Discharge and valley confinement determine width. Headwaters taper, tributaries share their receiving cross section, and some broad reaches split into braids or secondary coastal outlets. Widths are exaggerated for readability. Positive flows have a minimum nominal width of four millionths of the planet radius (40 cm at 100 km) to keep opposing banks distinct in the mesh. Headwaters still taper to a point. Zero runoff disables rivers. Retained basins have a level surface, a sampled shoreline and, where applicable, an outlet and downstream spillway. Lake contours use 96 radial samples, so a single basin cannot represent islands or deeply overhanging inlets.

The terrain and water meshes share these cross sections. The shader moves ripples along the baked travel times and adds whitewater on steep segments. Camera refinement, weather and the clock leave the graph and channel widths unchanged. The renderer runs no erosion or flow simulation. The standalone `RiverNetwork::step` reservoir model is optional for applications that explicitly track storage and discharge. Calling it on a separate graph leaves the rendered channels unchanged.

### Query and reuse a planet

Keep a `SurfaceSampler` for gameplay. Coordinates use body-local unit directions. Path levels and site depths use fractions of the body radius. The water and crossing queries report distances in meters.

```rust
use bevy_planet_engine::{Body, World};

let sampler = World::default().sampler(Body::Planet);
if let Some(point) = sampler.river_path(0).nth(2) {
    let water = sampler.water_at(point.direction);
    let boat_fits = sampler.navigable(point.direction, 0.6, 3.0);
    if let Some(crossing) = sampler.crossing(point.direction) {
        let ford = crossing.ford(0.4, 0.25, 1.0);
        let bridge = crossing.bridge(80.0, 0.08);
    }
}
```

`navigable` samples a local footprint. Both navigation and crossing checks reject overlapping whitewater, even if a different reach supplies the sampled depth. Check the entire route for a moving boat. A crossing is a candidate with dry approaches. Check obstructions, foundations and deck clearance separately. Use `branches()`, `branch_path(i)` and `lakes()` for secondary arms and standing water. For collision, `bed_mesh` includes the riverbed and ocean floor. Query the sampler directly for channels narrower than a collision triangle.

In a Bevy scene, query `Rivers` on the planet's terrain entity. Wait for `pending()` to clear before inspecting the network. Wet planets normally draw a single water mesh. Inserting the `TiledWater` resource before generation enables up to 24 independently culled water meshes per planet. Measure the draw-call cost for your camera path. Use `water_entities()` for all children. Water is range culled beyond 12 planet radii.

Version 0.3 uses the BPEPLN05 cache format. Regenerate BPEPLN04 files from the original world recipe because channel paths, widths and bed carving changed. `World::planet_cache_name` includes the format version, so a new bake can coexist with an old one.

Use `world.bake_planet(resolution)` and `PlanetBake::write_to` to save a trusted local cache before spawning. Restore with `world.read_planet(resolution, reader)` and spawn the bake alongside a matching `CelestialBody`. The plugin consumes the base mesh once. Each pending river renderer retains its own shared drainage data while other planets load. The cache contains terrain and hydrology. Spatial indices and GPU water geometry are rebuilt on load. Treat format, recipe and checksum errors as cache misses. Keep game saves separate.

```sh
cargo run --release --locked --example planet_cache -- target/planet-42.bpe
cargo run --release --locked -p planet-viewer -- --lake --clear --cache-dir target/planet-cache
```

The viewer caches only startup recipes. Repeat the second command to reuse the bake. Changing resolution or terrain inputs selects a new file. Old versions can be removed when no longer needed.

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

Use `--braid`, `--delta`, `--falls` or `--lake` instead of `--river` to inspect other features. Seed and terrain settings determine which features exist. Add `--sea -0.02 --relief 0.45` to the lake view for a low-relief basin.
