# Exploring a generated world

[Quick start](README.md) · [Viewer controls](#viewer-controls) · [Using the plugin](#add-to-a-game) · [Examples](#examples) · [Design references](#design-references)

The viewer opens on a planet and its moon. Pick a stretch of coastline from orbit and follow it down to the water. Along the way you can change the weather, raise the mountains or wind the clock back to see the same shore under a different sky.

![Seed 42 with clouds, sunlit ocean shelves, mountain ranges and a cratered moon](docs/system.png)

## Run

Clone the project and start the viewer with a recent stable Rust toolchain. You'll need a graphics driver that supports Bevy's native renderer. We tested the examples on Windows with Rust 1.99.1 and Bevy 0.20.1.

```sh
git clone https://github.com/dmoore-dwmmholdings/bevy-planet-engine.git
cd bevy-planet-engine
cargo run --locked
```

The first build takes a while because Cargo compiles Bevy. Once the window opens, press **2** to center the planet. Drag with the left mouse button to turn the view and scroll toward the coast. As the water fills the frame, drag vertically with the right button to bring the horizon into view.

If you'd like to see the flight first, run `cargo run --locked --release -p cinematic`. The [cinematic tour](#cinematic-tour) handles the camera for you.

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

## Design a planet

Press **G** in the viewer or Orbit Workshop and choose **Lagoon**. Try changing the palette to **Frozen**. The reefs and islands stay where they are, but ice and rock take on the colors of a colder world. Now switch the terrain to **Glaciers** and watch the shape of the coast change.

Choosing a new starting world resets its surface, sea level, climate and sky. It keeps your seed and crater count. If you find a sky color you like, the readout beside the swatches gives you its exact sRGB hex value.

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

The snow line moves uphill as you raise the temperature. Add moisture and grass and forest spread into drier areas. The shader also takes latitude, elevation and slope into account, so a steep ridge and a sheltered valley can look quite different. On spherical worlds, the shader paints the canopies and fungal growth directly onto the surface.

You can recreate a combination from the command line. Put the preset first so the options that follow override its defaults. Here the Fungal palette covers a chain of islands under a mint sky.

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
| `--atmosphere-m` | Explicit height above sea level in meters. Omit for automatic or set to 0 for airless. |
| `--cloud-base` | Low cloud base as a share of atmosphere height, 18/70–29/70, default 24/70 |
| `--haze`, `--wind` | 0–3 aerosol strength, −2 to 2 signed wind multiplier |
| `--storms`, `--weather-speed` | 0–2 storm intensity, 0–4 weather rate |
| `--time` | Starting time in seconds, also used for still captures |
| `--lod` | 0–10 geometry refinement levels, default 8 |

## Explore water

Once the drainage network is ready, press **R** to jump to a sunlit river. Scroll in until you can see the current bending around the banks. Press **2** to pull back into orbit.

The overlay estimates the tide and wave height directly below the camera. Over land, the numbers tell you how high the open sea would be at that point. To go straight back to the river on your next visit, start the viewer with `--river --altitude 0.009`.

Try `--lake`, `--falls`, `--braid` or `--delta` to inspect different parts of the drainage network. Add `--cache-dir target/planet-cache` to reuse the generated world on later launches. The [water guide](docs/water.md#query-and-reuse-a-planet) covers gameplay queries and cache loading.

| River current and banks | Wind waves and coastal foam |
| --- | --- |
| [![A river bend with shallow banks](docs/channels.png)](docs/channels.png) | [![Wind waves](docs/water-coast.png)](docs/water-coast.png) |

```sh
cargo run --locked -- --river --clear --altitude 0.009
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 72 --time 36
cargo run --locked -- --planet --yaw -36 --tilt 83 --altitude 0.009 --sea-wind 16 --clear
```

Open **G → Surface → World radius** and **G → Water** to experiment with the scale of the waves. In Orbit Workshop, the radius on the left sets how large the world looks in the scene. The physical radius on the right tells the water model how many meters that distance represents.

The prevailing wind scales the sea wind you set here. Turn the sea wind down to zero to see the tide on its own. If clouds block your view, press **C** or launch with `--clear`. The underlying weather keeps evolving.

| Viewer flags | Values |
| --- | --- |
| `--radius-km`, `--gravity` | 20–20,000 km (default 100 km). Gravity derives from radius unless overridden in m/s² (0.01–1,000). |
| `--sea-wind` | 0–32 m/s, default 10 |
| `--tides` | 0–5×, default 1 |
| `--runoff` | 0–3×, default depends on the preset |

The viewer moon completes an orbit in four minutes. In a host game the tidal forces follow the positions and masses of the scene's moons and stars. See [water research, equations and Bevy queries](docs/water.md) for the scale assumptions, limits, source papers and water balance tests.

## Watch the weather

Open **G → Atmosphere** in either editor. **Mode** switches between Automatic and Explicit. Adjusting **Height** switches to Explicit and shows meters. Switch back to Automatic to follow gravity again. See [how height is calculated](docs/weather.md#atmosphere-height).

```sh
cargo run --locked -- --planet --editor --atmosphere-m 15000
cargo run --locked -- --planet --atmosphere-m 0
```

Leave the camera still for half a minute and watch the shadows travel across the ocean. In the **G** panel you can reverse the wind with a negative value or turn storms down to zero to see only fair-weather clouds. Set weather speed to zero to hold the clouds still while the water moves. **Space** pauses the whole scene.

| Seed 42 · 0 seconds | Same camera · 36 seconds |
| --- | --- |
| [![Initial weather](docs/weather-0.png)](docs/weather-0.png) | [![Storm forming in the southwest](docs/weather-36.png)](docs/weather-36.png) |

```sh
cargo run --locked -- --planet --editor --time 36 --storms 1.3 --weather-speed 2
cargo run --locked -- --planet --altitude 0.009 --yaw -15 --tilt 85 --time 36
```

As you descend, look for wisps of cirrus above the broken middle layer. Lower down, stratus spreads into sheets and cumulus rises in rounded banks. Storms can grow tall enough to reach into the next layer. The [weather notes](docs/weather.md) explain how the renderer lights the clouds and how to sample precipitation with `world.weather(seconds).sample(direction)`.

![Clouds at several altitudes above the coast](docs/weather-coast.png)

## Detail from orbit to the surface

The viewer and workshop inspection camera can descend to 0.009 radii above the sampled surface. The same mountain pass on seed 2048 appears below. Both shots use identical surface shading and camera settings.

| Base mesh · `--lod 0` | Automatic detail · 85,275 extra vertices |
| --- | --- |
| [![Base mountain silhouette](docs/coarse.png)](docs/coarse.png) | [![Refined ridgeline](docs/ridge.png)](docs/ridge.png) |

```sh
cargo run --locked -- --planet --seed 2048 --altitude 0.022 --yaw -40 --tilt 72 --clear --capture ridge.png
```

From orbit, you're looking at the original mesh. Once the camera comes within 1.58 radii of the center, `PlanetPlugin` starts splitting edges around the point directly below you. It samples the new vertices with the same terrain function you can call from your own code. As you pull back, the plugin restores the original mesh.

With the engine material, the GPU blends newly split edges from the parent triangle to their sampled position. Normals and terrain attributes move with them. Triangle counts still change in steps. The camera viewport and perspective field of view influence the refinement radius. With the engine material and at least 65,536 base vertices, a separate outer mesh stays in place while a smaller patch updates, including when ground contacts are enabled.

The engine uses the same displaced vertex positions for color, depth and normal prepasses. Other materials receive a mesh with the transition baked into its vertices when refinement runs. Removing `TerrainLod` restores the base mesh if the engine still owns the displayed mesh.

The shader also reveals smaller features as they come into view. Look for layers in exposed rock, cracks in the ice and ripples along the dunes.

Use `LodSettings` to set a limit on how many extra vertices each body can use. Refinement stops at the last complete ring that fits within that limit.

```rust
use bevy_planet_engine::LodSettings;

app.insert_resource(LodSettings { levels: 8, max_extra_vertices: 160_000 });
```

Each body refines one patch at a time, so a sudden camera move can briefly leave the previous mesh visible. If ridgelines still look angular after the camera settles, raise the vertex budget. Refinement changes only the visible mesh. Any colliders you created stay as they were.

When several cameras can see a body, the closest active 3D camera with matching render layers drives refinement. Add `IgnoreTerrainLod` to a secondary camera to keep it from influencing the mesh.

To measure refinement, run `cargo run --release --locked --example planet_benchmark -- --contacts --repeat`. The example repeats a 240-frame camera path on a windowless 1440 × 900 target after a warm-up. Compare runs on the same build and machine. Earlier window-paced results use different timing. Add `--multi` for three planets, `--clouds` or `--fast-clouds` for cloud rendering, or `--tiles` for water culling. Use `--depth-prepass` and `--normal-prepass` to exercise additional terrain passes. It reports frame intervals including renderer pacing, changes in the total number of extra vertices and new mesh payload bytes. These are CPU-side mesh sizes before driver padding. Use a GPU profiler for actual transfer times.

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

Choose an existing output directory. With `--capture`, the viewer freezes the scene and renders at 1440 × 900 offscreen. It waits for water generation and 90 frames of idle terrain refinement. It then writes the PNG and exits. The overlay stays hidden, but you can include the generator panel with `--editor`.

To keep looking around after the scene loads, leave off `--capture FILE.png`. You can still freeze the scene with `--still` or hide the overlay with `--no-hud`.

Seeds are unsigned 32-bit integers. The viewer accepts 0–10,000 impacts and a sea level from −0.02 to 0.02 in units of radius. Defaults are seed 42, 1,600 impacts and sea level 0.002.

## Cinematic tour

[![The first twelve cinematic shots in playback order](docs/cinematic.png)](docs/cinematic.md)

Run `cargo run --locked --release -p cinematic` to watch the 130-second loop. Press **Space** to pause and use the arrow keys to move between shots. For Earthrise, jump straight to the lunar surface with `cargo run --locked --release -p cinematic -- --time 50`.

For the [terrain deformation demo](docs/deformation.md), run `cargo run --locked --release -p cinematic -- --time 120`. Watch the tracks cross the crater and fade in the wind.

The [shot list](docs/cinematic.md) gives the start time of each scene and explains how to save a frame. For a closer look at the Sun, the [stellar rendering notes](docs/stars.md) cover granulation, limb darkening and sunspots.

For an interactive [convoy mission](docs/interactive-terrain.md), run `cargo run --locked --release -p cinematic -- --convoy`. The column will try to cross a river and reach the marker. Click to redirect it or right-click to launch a shell. Press **Tab** to change views.

## Orbit Workshop

![Inspecting a planet with both panels open](docs/workshop.png)

Run `cargo run --locked -p sandbox -- --editor` to open the generator in the [sandbox](demos/sandbox). Choose a planet or a rocky moon, then set its size and seed. Press **G** to edit a planet. While you're inspecting it, drag to rotate and scroll toward the surface. Press **Tab** to return to the system.

Click or drag to place a preview, or adjust its distance and angle in the panel. A mint orbit means the preview is clear of the other orbital bands. Red warns of an overlap. Nothing pulls on the preview until you press **Enter** to launch it.

The sun stays fixed. Each new body starts with the speed it would need for a circular orbit around that sun alone. As the other bodies tug on it, its path can drift away from the guide circle.

Use **Space** to pause and **comma** or **period** to change speed. **S** changes the star's temperature and seed. **Backspace** removes the most recent body, including either of the two starting worlds. The workshop keeps the system in memory until you close it.

## Add to a game

You can bring the world you designed in the viewer into your own Bevy scene. Start with the same seed and preset, then copy across the values you changed.

```toml
[dependencies]
bevy = "0.20.1"
bevy-planet-engine = "0.4.0"
```

If your app already has a 3D camera, call `add_worlds` after you register `DefaultPlugins`. The plugin uses that camera and leaves the controls to you.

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

The planet and sun each take a seed, radius and mass. Move either entity and the lighting follows. If you want a hotter star, try `CelestialBody::new(BodyKind::Sun(Star { seed: 7, kelvin: 8200.0, activity: 0.7 }), 1.2, 120.0)` with `BodyKind` and `Star` imported from `bevy_planet_engine`.

The plugin builds the first mesh synchronously. When you're generating several worlds, try `.with_resolution(64)` to keep that initial cost down. Changing a planet's shape rebuilds the mesh, while edits to the palette, climate or atmosphere reuse it.

### Bring a preset into the scene

Here’s the same Fungal world with island terrain and a mint sky from the [viewer example](#design-a-planet).

```rust
use bevy_planet_engine::{BodyKind, CelestialBody, Preset, Terrain};

let mut world = Preset::Fungal.world(42);
world.profile.terrain = Terrain::Islands;
world.profile.sky = 0x39ffd3;
world.profile.moisture = 0.3;
world.profile.clouds = 0.2;
let body = CelestialBody::new(BodyKind::Planet(world), 1.0, 1.0);
```

In the startup system, replace the original planet spawn with `commands.spawn(body)`. If you’d like to add a landmark, attach it to that entity. It will follow the planet even when the plugin replaces the surface mesh.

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

The sun stays fixed because it has `GravityMember` and no `Velocity`. The planet has both, so the solver advances its orbit in `FixedUpdate` with leapfrog integration. Keep the bodies in the same coordinate system. The gravitational constant defaults to 1 in game units, and you can pause the simulation by setting `Gravity.time_scale` to zero.

The solver handles pairwise attraction. For collisions, astronomical distances or long-term orbital accuracy, use a physics system suited to those requirements.

## Reuse the terrain

If you only need geometry, you can build a mesh directly from the seed. The same world settings can produce both a planet and its rocky moon.

```rust
use bevy_planet_engine::{Body, World};

let world = World { seed: 2048, ..World::default() };
let planet = world.mesh(Body::Planet, 90);
let moon = world.mesh(Body::Moon, 90);
```

Both are indexed Bevy meshes of nominal radius 1. The subdivision argument controls the number of points inserted along each original icosahedron edge. Each mesh contains `20 × (subdivisions + 1)²` triangles. The viewer uses 190 subdivisions per body. Lower this value when generating many bodies.

On the planet, the generator samples warped noise in three dimensions and traces mountain ridges along plate boundaries. On the moon, a spatial grid narrows each sample to nearby craters.

The first UV channel stores elevation alongside moisture on the planet or albedo on the moon. The planetary mesh stops at sea level, but the shader can still read the depth of the seabed from that channel. This is what lets shallow shelves show through the water.

## Examples

The [minimal Bevy app](examples/minimal.rs) is a good place to see exactly what the plugin needs. Run it with `cargo run --locked --example minimal`. For a more involved example, [pick a point on a rotating world](docs/rts.md) and follow it as the planet turns.

You can also take the same climate settings into a flat landscape or a side view. Each generator creates its own geography from the seed.

## Build a flat 3D game world

![A temperate coastline on an XZ terrain grid](docs/flat.png)

Register `FlatTerrainPlugin` and attach `FlatWorld::default()` to a perspective `Camera3d`. The terrain streams in around that camera as you move. To try the sky over an existing scene, set `radius` to zero. The [flat terrain guide](docs/flat.md) shows how to sample heights and normals and build triangle colliders.

```sh
cargo run --locked --example flat
cargo run --locked --example flat -- --preset lagoon --height 69 --pitch -12
cargo run --locked --example flat -- --sky-only --pitch 22
```

Use **WASD** to move, **right drag** or **arrow keys** to look around, **Q / E** for altitude and **F** to follow the ground. Keys **1–6** change worlds.

## Build a 2D world

![Side-view terrain and atmosphere in Bevy](docs/landscape.png)

For a side view, add `Landscape2dPlugin` and put `Landscape2d::new(Preset::Temperate.world(42))` on your `Camera2d`. The [side-view guide](docs/landscape.md) explains how to keep the collision geometry and the visible ground in sync.

Run `cargo run --locked --example landscape` and press **G** to place a sprite on the ground. Use **WASD** to move, **− / +** to zoom and **1–6** to switch worlds.

## Verify

Before publishing a release that changes lighting in `src/surface.wesl`, notify the maintainers of games that patch it. Coordinate the first release with `SurfaceLight` so they can [remove the shader patch and cursor tag](docs/rts.md#reveal-terrain-under-the-cursor) when they upgrade.

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cargo doc --locked --no-deps -p bevy-planet-engine
cargo publish --dry-run --locked -p bevy-planet-engine
```

Run the optional GPU checks on a machine with graphics support. They compare offscreen frames for terrain prepasses, secondary cameras, cursor lighting and cloud shadows.

```sh
cargo test --locked --release -p bevy-planet-engine --test terrain_prepass --test surface_light -- --ignored --nocapture
```

The tests cover terrain generation, weather, water, gravity and the camera controls. To check the rendered result on your GPU, use the [capture commands](#reproduce-a-view).

## Design references

Sebastian Lague’s [Coding Adventure](https://www.youtube.com/watch?v=lctXaT9pxA0) inspired this independent implementation. The [archived video description](https://archive.ventilaar.net/watch?v=lctXaT9pxA0) preserves the original links.

- [Four ways to create a mesh for a sphere](https://medium.com/game-dev-daily/four-ways-to-create-a-mesh-for-a-sphere-d7956b825db4) compares area distortion and sampling error. A shared-vertex icosphere keeps samples away from the pole crowding of latitude grids.
- [Red Blob Games on spherical Voronoi regions](https://www.redblobgames.com/x/1842-delaunay-voronoi-sphere/) motivates jittered Fibonacci sites. The difference between the nearest two distances identifies plate margins without building a Delaunay mesh.
- [Inigo Quilez on smooth minimum](https://iquilezles.org/articles/smin/) ([archive](https://archive.ph/9Z4dZ)) gives the polynomial blend for joining impact bowls, floors and ejecta.
- [Ben Golus on triplanar normal mapping](https://bgolus.medium.com/normal-mapping-for-a-triplanar-shader-10bf39dca05a) explains how to orient projected normals before blending. This avoids a longitude seam and preserves the underlying surface normal.
- [KinoBloom](https://github.com/keijiro/KinoBloom) is the visual reference for highlight diffusion. Bevy provides the HDR bloom pass.
- [Textures.com](https://www.textures.com/) is the video’s material library reference. All surface detail here is generated locally. No third-party texture downloads or accounts are required.
