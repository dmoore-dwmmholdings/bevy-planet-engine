# Bevy Planet Engine

Seeded planets, moons and stars for Bevy 0.20. Includes a reusable plugin, an interactive viewer, a hands-free cinematic tour and a solar-system sandbox. Inspired by Sebastian Lague’s [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0).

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
| `cargo run --locked -p cinematic` | A looping one-minute tour with six camera moves and no interface |
| `cargo run --locked -p sandbox` | Orbit Workshop, an interactive solar system |
| `cargo run --locked` | The original planet and moon viewer with altitude and tilt controls |
| `cargo run --locked --example minimal` | A [small host game](examples/minimal.rs) using the plugin |

## Add to a game

Add this dependency to a Bevy 0.20.1 project. Cargo resolves it from GitHub.

```toml
[dependencies]
bevy = "0.20.1"
bevy-planet-engine = { git = "https://github.com/dmoore-dwmmholdings/bevy-planet-engine.git" }
```

Register `PlanetPlugin` after `DefaultPlugins`. Use the game's own 3D camera. Both demos are separate workspace packages that consume the library through a path dependency.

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

The constructors take a seed, nominal radius and mass. The body root owns the transform. The plugin puts meshes on children and updates light direction and texture coordinates as the root moves or rotates. Editing `CelestialBody` regenerates the visual children synchronously. Use `.with_resolution(64)` for smaller or more numerous objects. Spawn a custom star with `CelestialBody::new(BodyKind::Sun(Star { seed: 7, kelvin: 8200.0, activity: 0.7 }), 1.2, 120.0)`.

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

![Procedurally generated star with granulation and corona](docs/sun.png)

The [cinematic project](demos/cinematic) starts automatically. Space pauses, and the left and right arrows change shots. To capture the star, run `cargo run --locked -p cinematic -- --time 34 --capture sun.png`. The [stellar rendering notes](docs/stars.md) trace granulation, limb darkening and sunspots to their sources and describe the visual approximations.

## Orbit Workshop

![Orbit Workshop with an ocean world ready for placement](docs/workshop.png)

1. Select a planet or rocky moon. Change seed, sea level or crater count, and radius. Use **Tab** to inspect the preview and return to the system.
2. Click or drag in the system to set a position, or adjust distance and angle. Mint marks the preview. Red means the new orbit would overlap an existing orbital band.
3. Press **Enter** to launch with a tangential velocity. The preview stays outside gravity until placement. Adjust settings or click a new orbit to prepare another body.
4. **Space** pauses, **comma / period** change speed, **S** changes star temperature and seed, and **Backspace** removes the last orbiting body. The two starting examples can both be removed.

The [sandbox](demos/sandbox) uses a fixed sun. Planets and rocky bodies attract one another. The circles are radial guides, not predictions. Starting orbits are circular relative to the sun, and perturbations can change them over time. Sessions are in memory.

## Viewer controls

![Looking toward the coast from a clearance of 0.009 radii](docs/coast.png)

| Input | Action |
| --- | --- |
| 1 / 2 / 3 | Frame the pair, the planet or the moon. Press again to reset the camera. |
| Left drag / wheel | Orbit / zoom. Zooming through the pair view focuses the planet. Select 3 to approach the moon. |
| Right drag vertically | Tilt from a downward view toward the horizon |
| P / N | Previous / next seed. Both worlds regenerate in the background. |
| [ / ] | Lower / raise sea level in steps of 0.2% of planet radius |
| Left / right arrow | Change the sun direction |
| C / Space | Toggle clouds / freeze cloud and ocean motion |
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

`--capture` opens a graphics window, freezes motion, hides the overlay, saves a PNG after 90 frames and exits. Use an existing output directory. To explore interactively, omit `--capture FILE.png`. Use `--still` or `--no-hud` independently.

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

The viewer targets a minimum altitude of 0.009 body radii above the sampled surface. It slows camera movement and adds finer shading at close range. Mesh resolution stays fixed, so steep ridges can show facets. Relief and distances are exaggerated, and plate boundaries, atmosphere and weather are visual approximations.

## Verify

```sh
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

Tests exercise mesh geometry, deterministic generation, camera clearance, controls, background regeneration, gravity, launch, pause and undo. Use the capture commands above to check GPU rendering separately.

## Design references

The [archived video description](https://archive.ventilaar.net/watch?v=lctXaT9pxA0) preserves the original URLs. This is an independent implementation.

- [Four ways to create a mesh for a sphere](https://medium.com/game-dev-daily/four-ways-to-create-a-mesh-for-a-sphere-d7956b825db4) compares area distortion and sampling error. A shared-vertex icosphere keeps samples away from the pole crowding of latitude grids.
- [Red Blob Games on spherical Voronoi regions](https://www.redblobgames.com/x/1842-delaunay-voronoi-sphere/) motivates jittered Fibonacci sites. The difference between the nearest two distances identifies plate margins without building a Delaunay mesh.
- [Inigo Quilez on smooth minimum](https://iquilezles.org/articles/smin/) ([archive](https://archive.ph/9Z4dZ)) gives the polynomial blend for joining impact bowls, floors and ejecta.
- [Ben Golus on triplanar normal mapping](https://bgolus.medium.com/normal-mapping-for-a-triplanar-shader-10bf39dca05a) explains how to orient projected normals before blending. This avoids a longitude seam and preserves the underlying surface normal.
- [KinoBloom](https://github.com/keijiro/KinoBloom) is the visual reference for highlight diffusion. Bevy provides the HDR bloom pass.
- [Textures.com](https://www.textures.com/) is the video’s material library reference. All surface detail here is generated locally. No third-party texture downloads or accounts are required.
