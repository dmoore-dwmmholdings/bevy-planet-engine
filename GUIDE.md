# Bevy Planet Engine guide

[Quick start](README.md) · [Game integration](#add-to-a-game) · [RTS example](docs/rts.md) · [Viewer controls](#viewer-controls) · [Verification](#verify)

Seeded flat worlds, side-view landscapes, planets, moons and stars for Bevy 0.20. Includes a reusable plugin, an interactive viewer, a hands-free cinematic tour and a solar-system sandbox. Inspired by Sebastian Lague’s [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0).

![Seed 42 with clouds, sunlit ocean shelves, mountain ranges and a cratered moon](docs/system.png)

## Run

Install a recent stable Rust toolchain and a graphics driver that supports Bevy’s native renderer. The viewer was tested on Windows with Rust 1.99.1 and Bevy 0.20.1.

```sh
git clone https://github.com/dmoore-dwmmholdings/bevy-planet-engine.git
cd bevy-planet-engine
cargo run --locked
```

The first build compiles Bevy. Each executable embeds its shader and generates its own textures. Append `--release` to the Cargo command for optimized dependencies.

| Launch from the repository root | What opens |
| --- | --- |
| `cargo run --locked -p cinematic` | A [two-minute tour](docs/cinematic.md) with twelve shots, from the coast to Earthrise |
| `cargo run --locked -p sandbox` | Orbit Workshop, an interactive solar system |
| `cargo run --locked` | Planet and moon viewer with a live generator, altitude and tilt controls |
| `cargo run --locked --example flat` | A [flat 3D game world](docs/flat.md) with streaming terrain and a standalone sky option |
| `cargo run --locked --example landscape` | A [2D side-scrolling landscape](docs/landscape.md) with an animated atmosphere |
| `cargo run --locked --example minimal` | A [small host game](examples/minimal.rs) using the plugin |

## Build a flat 3D game world

![A temperate coastline on an XZ terrain grid](docs/flat.png)

Use `FlatTerrainPlugin` and attach `FlatWorld::default()` to your perspective `Camera3d`. Chunks load around the camera. Your game can sample heights and normals, build triangle colliders, or use the atmosphere alone by setting `radius` to zero. See the [integration guide](docs/flat.md) and [playable example](examples/flat.rs).

```sh
cargo run --locked --example flat
cargo run --locked --example flat -- --preset lagoon --height 69 --pitch -12
cargo run --locked --example flat -- --sky-only --pitch 22
```

Use **WASD** to move, **right drag** or **arrow keys** to look around, **Q / E** for altitude and **F** to follow the ground. Keys **1–6** change worlds.

## Build a 2D world

![Side-view terrain and atmosphere in Bevy](docs/landscape.png)

Add `Landscape2dPlugin` to a Bevy game and put `Landscape2d::new(Preset::Temperate.world(42))` on its `Camera2d`. The [integration guide](docs/landscape.md) covers collision geometry, atmosphere controls and the host clock. In the [demo](examples/landscape.rs), use **WASD** to move, **− / +** to zoom, **1–6** to switch worlds and **G** to show a sprite on the sampled ground.

## Design a planet

Press **G** in the viewer or Orbit Workshop. Pick a starting world, then change its terrain and biome palette independently. Choosing another starting world resets the surface, sea, climate and sky while preserving the seed and crater count. Click a swatch for a different atmosphere. The readout gives the exact sRGB hex value.

![Fungal planet with the interactive generator open](docs/editor.png)

| Starting world | Terrain | Surface character |
| --- | --- | --- |
| Temperate | Continents | Coastal shelves, dry belts, forests and snowy ranges |
| Desert | Dunes | Wind-aligned dunes and mesas |
| Frozen | Glaciers | Fractured ice and polar seas |
| Volcanic | Calderas | Cratered cones, emissive lava and dark crust |
| Fungal | Spires | Purple highlands and luminous turquoise patches |
| Lagoon | Islands | Shallow reefs and green archipelagos |

| Desert | Frozen | Volcanic | Lagoon |
| --- | --- | --- | --- |
| [![Dunes](docs/desert.png)](docs/desert.png) | [![Ice](docs/frozen.png)](docs/frozen.png) | [![Lava](docs/volcanic.png)](docs/volcanic.png) | [![Reefs](docs/lagoon.png)](docs/lagoon.png) |

Temperature moves the snow line. Moisture changes the balance between dry ground, grass and forest. The shader blends biomes using local moisture, latitude, altitude and slope. Forest canopies and fungal growth are surface patterns. There are no individual plants or trees.

For a repeatable combination, pass the preset first and overrides afterward. This example grows fungal biomes on islands under a mint sky.

```sh
cargo run --locked -- --planet --editor --preset fungal --terrain islands --sky 39FFD3 --moisture 0.3 --clouds 0.2
```

| Viewer flags | Values |
| --- | --- |
| `--preset`, `--palette` | Any starting world in the table |
| `--terrain` | Any terrain in the table |
| `--relief`, `--frequency`, `--roughness` | 0.1–2, 0.35–3.5, 0–2. Higher frequency makes land features smaller. |
| `--temperature`, `--moisture` | −1 to 1 |
| `--sky`, `--density`, `--clouds` | RRGGBB, 0–3, 0–2 |
| `--low-clouds`, `--mid-clouds`, `--high-clouds` | Independent density multipliers from 0 to 2 |
| `--cloud-base` | Low cloud base in radii, 0.018–0.029, default 0.024 |
| `--haze`, `--wind` | 0–3 aerosol strength, −2 to 2 signed wind multiplier |
| `--storms`, `--weather-speed` | 0–2 storm intensity, 0–4 weather rate |
| `--time` | Starting time in seconds, also used for still captures |
| `--lod` | 0–10 geometry refinement levels, default 8 |

## Explore water

Press **R** in the viewer to find a large sunlit river. Scroll toward a bend to see the current, or start directly over it with `--river --altitude 0.009`. Press **2** to return to orbit. In the planet view the overlay reports the tide and wave at the point directly below the camera. These are predictions for an open water surface even when the camera is over land.

| River current and banks | Wind waves and coastal foam |
| --- | --- |
| [![A river bend with shallow banks](docs/channels.png)](docs/channels.png) | [![Wind waves](docs/water-coast.png)](docs/water-coast.png) |

```sh
cargo run --locked -- --river --clear --altitude 0.009
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 72 --time 36
cargo run --locked -- --planet --yaw -36 --tilt 83 --altitude 0.009 --sea-wind 16 --clear
```

The **Water** section of **G** controls the physical world radius, reference sea wind, tide multiplier and runoff. In Orbit Workshop the radius in the left panel controls the body's size in the scene. The physical radius in the right panel sets the conversion to meters. Weather wind also scales the reference sea wind. Setting sea wind to zero isolates tides. **C** and `--clear` hide the clouds without turning off the underlying weather simulation.

| Viewer flags | Values |
| --- | --- |
| `--radius-km`, `--gravity` | 20–20,000 km, 0.5–40 m/s². Defaults are 100 km and 9.81 m/s². |
| `--sea-wind` | 0–32 m/s, default 10 |
| `--tides` | 0–5×, default 1 |
| `--runoff` | 0–3×, default depends on the preset |

The viewer moon completes an orbit in four minutes. In a host game the tidal forces follow the positions and masses of the scene's moons and stars. See [water research, equations and Bevy queries](docs/water.md) for the scale assumptions, limits, source papers and water balance tests.

## Watch the weather

In the **G** panel, change haze, cloud cover, wind, storms and weather speed. Negative wind reverses the prevailing wind. Speed zero freezes just that planet’s weather. A storm setting of zero keeps fair-weather clouds. The viewer's **C** key hides clouds, rain and their shadows. **Space** pauses the scene.

| Seed 42 · 0 seconds | Same camera · 36 seconds |
| --- | --- |
| [![Initial weather](docs/weather-0.png)](docs/weather-0.png) | [![Storm forming in the southwest](docs/weather-36.png)](docs/weather-36.png) |

```sh
cargo run --locked -- --planet --editor --time 36 --storms 1.3 --weather-speed 2
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 85 --time 36
```

Fly through low stratus and cumulus, broken middle clouds and fast high cirrus. Storm towers can grow across the gaps. Watch their shadows move over the ocean, then look toward the horizon to see the atmosphere scatter the sunlight. The [research and implementation notes](docs/weather.md) explain the rendering model and how to query regional precipitation with `world.weather(seconds).sample(direction)`.

![Clouds at several altitudes above the coast](docs/weather-coast.png)

## Add to a game

Add the engine to a Bevy 0.20.1 project.

```toml
[dependencies]
bevy = "0.20.1"
bevy-planet-engine = "0.1.0"
```

Register `PlanetPlugin` after `DefaultPlugins`. Use the game's own 3D camera. The viewer, sandbox and cinematic tour are separate workspace packages that consume the library through a path dependency.

```rust
use bevy::prelude::*;
use bevy_planet_engine::{CelestialBody, PlanetPlugin, Starfield};

fn add_worlds(app: &mut App) {
    app.add_plugins(PlanetPlugin)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Starfield); // optional background
            commands.spawn(CelestialBody::planet(42, 1.0, 1.0));
            commands.spawn((
                CelestialBody::sun(14, 1.05, 500.0),
                Transform::from_xyz(-5.5, 1.6, 2.5),
            ));
        });
}
```

The constructors take a seed, nominal radius and mass. The body root owns the transform. The plugin puts meshes on children and updates light direction and texture coordinates as the root moves or rotates. Shape edits rebuild the base mesh synchronously in the plugin. Planet palette, climate and atmosphere edits keep the existing mesh. Use `.with_resolution(64)` for smaller or more numerous objects. Spawn a custom star with `CelestialBody::new(BodyKind::Sun(Star { seed: 7, kelvin: 8200.0, activity: 0.7 }), 1.2, 120.0)`.

### Customize a body

```rust
use bevy_planet_engine::{BodyKind, CelestialBody, Preset, Terrain};

let mut world = Preset::Fungal.world(42);
world.profile.terrain = Terrain::Islands;
world.profile.sky = 0x39ffd3;
world.profile.moisture = 0.3;
world.profile.clouds = 0.2;
let body = CelestialBody::new(BodyKind::Planet(world), 1.0, 1.0);
```

Spawn `body` as above. Existing code that lists all `World` fields must add `profile: Default::default()` or use `..World::default()`.

### Physics options

For a game with an existing physics backend, attach its rigid body and sphere collider to the same root. Use `body.radius` for the nominal radius and `body.mass` for mass. Keep root scale at one. For terrain-aware contacts, cache `world.sampler(Body::Planet)`, transform the query direction into local space, and multiply `sampler.radius(direction)` by `body.radius`. The continuous height function can differ slightly from the triangulated mesh.

For built-in orbits, register `GravityPlugin` alongside `PlanetPlugin` and add this startup system. Use only one physics integrator per body.

```rust
use bevy::prelude::*;
use bevy_planet_engine::{CelestialBody, Gravity, GravityMember, Velocity};

fn orbit(mut commands: Commands, gravity: Res<Gravity>) {
    commands.spawn((CelestialBody::sun(14, 1.2, 120.0), GravityMember));
    commands.spawn((
        CelestialBody::planet(42, 0.6, 0.05),
        Transform::from_xyz(6.0, 0.0, 0.0),
        GravityMember,
        Velocity(Vec3::Z * gravity.circular_speed(120.0, 6.0)),
    ));
}
```

`GravityMember` opts a root into pairwise gravity. Members without `Velocity` are stationary sources. Dynamic members use leapfrog integration in `FixedUpdate`. All positions must share one coordinate system. The default gravitational constant is 1 in game units. Set `Gravity.time_scale` to 0 to pause. Collision response, stable long-term orbits and astronomical scale precision are outside this solver.

## Cinematic tour

[![The twelve cinematic shots in playback order](docs/cinematic.png)](docs/cinematic.md)

The [cinematic project](demos/cinematic) starts automatically. Space pauses, and the left and right arrows change shots. Jump to Earthrise with `cargo run --locked -p cinematic -- --time 50`. See the [shot list and capture guide](docs/cinematic.md) for the cloud passes, storm and wide view. The [stellar rendering notes](docs/stars.md) trace granulation, limb darkening and sunspots to their sources and describe the visual approximations.

## Orbit Workshop

![Inspecting a planet with both panels open](docs/workshop.png)

1. Select a planet or rocky moon. Change seed, sea level or crater count, and radius. Use **G** to edit a planet. Press **Tab** to inspect it, drag to rotate and scroll to approach the surface. Press **Tab** again to return to the system. Launch with the current settings or start directly in Inspect with `cargo run --locked -p sandbox -- --editor`.
2. Click or drag in the system to set a position, or adjust distance and angle. Mint marks the preview. Red means the new orbit would overlap an existing orbital band.
3. Press **Enter** to launch with a tangential velocity. The preview stays outside gravity until placement. Adjust settings or click a new orbit to prepare another body.
4. **Space** pauses, **comma / period** change speed, **S** changes star temperature and seed, and **Backspace** removes the last orbiting body. The two starting examples can both be removed.

The [sandbox](demos/sandbox) uses a fixed sun. Planets and rocky bodies attract one another. The circles are radial guides, not predictions. Starting orbits are circular relative to the sun, and perturbations can change them over time. Sessions are in memory.

## Viewer controls

![Looking toward the coast from a clearance of 0.009 radii](docs/coast.png)

| Input | Action |
| --- | --- |
| G | Toggle the planet generator |
| R | Locate a sunlit river when a drainage network is available |
| 1 / 2 / 3 | Frame the pair, the planet or the moon. Press again to reset the camera. |
| Left drag / wheel | Orbit / zoom. Zooming through the pair view focuses the planet. Select 3 to approach the moon. |
| Right drag vertically | Tilt from a downward view toward the horizon |
| P / N | Previous / next seed. Both worlds regenerate in the background. |
| [ / ] | Lower / raise sea level in steps of 0.2% of planet radius |
| Left / right arrow | Change the sun direction |
| C / Space | Toggle clouds / freeze weather and ocean motion |
| H | Toggle the overlay |

## Reproduce a view

```sh
cargo run --locked -- --seed 42 --capture system.png
cargo run --locked -- --moon --seed 42 --impacts 1600 --capture moon.png
cargo run --locked -- --planet --seed 2048 --sea 0 --clear --capture planet.png
cargo run --locked -- --moon --altitude 0.009 --yaw -35 --tilt 75 --capture lunar.png
cargo run --locked -- --planet --altitude 0.009 --yaw -36 --tilt 83 --clear --capture coast.png
```

| Seed 42 · 1,600 impacts | Seed 2048 · sea level 0 |
| --- | --- |
| [![Moon close-up](docs/moon.png)](docs/moon.png) | [![Cloudless planet](docs/planet.png)](docs/planet.png) |

`--capture` opens a graphics window, freezes motion, hides the overlay, keeps the generator visible if requested with `--editor`, saves a PNG after 90 frames with no pending refinement and exits. Use an existing output directory. To explore interactively, omit `--capture FILE.png`. Use `--still` or `--no-hud` independently.

Seeds are unsigned 32-bit integers. The viewer accepts 0–10,000 impacts and a sea level from −0.02 to 0.02 in units of radius. Defaults are seed 42, 1,600 impacts and sea level 0.002.

## Reuse the terrain

```rust
use bevy_planet_engine::{Body, World};

let world = World { seed: 2048, ..World::default() };
let planet = world.mesh(Body::Planet, 90);
let moon = world.mesh(Body::Moon, 90);
```

Both are indexed Bevy meshes of nominal radius 1. The subdivision argument controls the number of points inserted along each original icosahedron edge. Each mesh contains `20 × (subdivisions + 1)²` triangles. The viewer uses 190 subdivisions per body. Lower this value when generating many bodies.

- The CPU samples warped gradient noise in 3D. Ridged noise follows the boundaries between spherical regions. On the moon, a spatial grid limits each sample to local impacts.
- UV0 carries signed elevation and moisture on the planet, or elevation and albedo on the moon. The mesh clips submerged terrain to sea level while retaining its depth for the ocean shader.
- The shader combines projected normal maps, latitude, elevation and moisture with directional lighting. It adds ocean highlights, cloud shadows, atmospheric limb glow, a procedural star field and HDR bloom.

## Detail from orbit to the surface

The viewer and workshop inspection camera can descend to 0.009 radii above the sampled surface. The same mountain pass on seed 2048 appears below. Both shots use identical surface shading and camera settings.

| Base mesh · `--lod 0` | Automatic detail · 85,275 extra vertices |
| --- | --- |
| [![Base mountain silhouette](docs/coarse.png)](docs/coarse.png) | [![Refined ridgeline](docs/ridge.png)](docs/ridge.png) |

```sh
cargo run --locked -- --planet --seed 2048 --altitude 0.022 --yaw -40 --tilt 72 --clear --capture ridge.png
```

`PlanetPlugin` installs terrain refinement for planets and moons. At orbital distances it uses the original mesh. Within 1.58 radii of the center, the nearest active 3D camera drives progressively finer rings around the point below it. Each ring splits shared edges, samples the same terrain as the physics API and blends new vertices into the surrounding mesh. Zooming out restores the original mesh. The shader independently fades in finer triplanar textures, layers of exposed rock, ice cracks, wave crests and dune ripples.

Set the global budget through a resource. The vertex cap applies to each body. Refinement ends at the last complete ring that fits.

```rust
use bevy_planet_engine::LodSettings;

app.insert_resource(LodSettings { levels: 8, max_extra_vertices: 160_000 });
```

Each body keeps one refinement job in flight. Fast camera movement can briefly leave the previous mesh visible. Low budgets can leave angular ridges. The nearest active 3D camera with intersecting render layers gets priority. Mark auxiliary cameras with `IgnoreTerrainLod` to opt out. The plugin leaves colliders unchanged. Terrain relief, atmospheric scattering and weather are visual approximations.

## Verify

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo doc --locked --no-deps -p bevy-planet-engine
cargo publish --dry-run --locked -p bevy-planet-engine
```

Tests exercise wave dispersion, equilibrium tides, river water balance, weather timing, storm sampling, terrain families, closed edges, refinement budgets, mesh restoration, deterministic generation, camera clearance, controls, background regeneration, gravity, launch, pause and undo. Use the capture commands above to check GPU rendering separately.

## Design references

The [archived video description](https://archive.ventilaar.net/watch?v=lctXaT9pxA0) preserves the original URLs. This is an independent implementation.

- [Four ways to create a mesh for a sphere](https://medium.com/game-dev-daily/four-ways-to-create-a-mesh-for-a-sphere-d7956b825db4) compares area distortion and sampling error. A shared-vertex icosphere keeps samples away from the pole crowding of latitude grids.
- [Red Blob Games on spherical Voronoi regions](https://www.redblobgames.com/x/1842-delaunay-voronoi-sphere/) motivates jittered Fibonacci sites. The difference between the nearest two distances identifies plate margins without building a Delaunay mesh.
- [Inigo Quilez on smooth minimum](https://iquilezles.org/articles/smin/) ([archive](https://archive.ph/9Z4dZ)) gives the polynomial blend for joining impact bowls, floors and ejecta.
- [Ben Golus on triplanar normal mapping](https://bgolus.medium.com/normal-mapping-for-a-triplanar-shader-10bf39dca05a) explains how to orient projected normals before blending. This avoids a longitude seam and preserves the underlying surface normal.
- [KinoBloom](https://github.com/keijiro/KinoBloom) is the visual reference for highlight diffusion. Bevy provides the HDR bloom pass.
- [Textures.com](https://www.textures.com/) is the video’s material library reference. All surface detail here is generated locally. No third-party texture downloads or accounts are required.
