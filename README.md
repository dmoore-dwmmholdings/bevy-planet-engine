# Bevy Planet Engine

A seeded ocean world and a cratered satellite, generated in Rust and rendered in Bevy. Inspired by Sebastian Lague’s [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0).

![Seed 42 with clouds, sunlit ocean shelves, mountain ranges and a cratered moon](docs/system.png)

## Run

Install a recent stable Rust toolchain and a graphics driver that supports Bevy’s native renderer. The viewer was tested on Windows with Rust 1.99.1 and Bevy 0.20.1.

```sh
git clone https://github.com/dmoore-dwmmholdings/bevy-planet-engine.git
cd bevy-planet-engine
cargo run --locked
```

The first build compiles Bevy. The executable embeds its shader and generates its own textures. Use `cargo run --locked --release` for optimized dependencies.

| Input | Action |
| --- | --- |
| 1 / 2 / 3 | Frame the pair, the planet or the moon. Press again to reset the camera. |
| Left drag / wheel | Orbit / zoom |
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

The viewer uses a fixed mesh resolution, exaggerated relief and compressed distances for orbital views. Plate boundaries, atmosphere and weather are visual approximations. The bodies stay in place. There is no orbital physics or ground-level streaming.

## Verify

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Tests exercise mesh closure, normals, seed repeatability, crater shape, ocean depth, keyboard controls and background regeneration. Use the capture commands above to check the GPU rendering separately.

## Design references

The [archived video description](https://archive.ventilaar.net/watch?v=lctXaT9pxA0) preserves the original URLs. This is an independent implementation.

- [Four ways to create a mesh for a sphere](https://medium.com/game-dev-daily/four-ways-to-create-a-mesh-for-a-sphere-d7956b825db4) compares area distortion and sampling error. A shared-vertex icosphere keeps samples away from the pole crowding of latitude grids.
- [Red Blob Games on spherical Voronoi regions](https://www.redblobgames.com/x/1842-delaunay-voronoi-sphere/) motivates jittered Fibonacci sites. The difference between the nearest two distances identifies plate margins without building a Delaunay mesh.
- [Inigo Quilez on smooth minimum](https://iquilezles.org/articles/smin/) ([archive](https://archive.ph/9Z4dZ)) gives the polynomial blend for joining impact bowls, floors and ejecta.
- [Ben Golus on triplanar normal mapping](https://bgolus.medium.com/normal-mapping-for-a-triplanar-shader-10bf39dca05a) explains how to orient projected normals before blending. This avoids a longitude seam and preserves the underlying surface normal.
- [KinoBloom](https://github.com/keijiro/KinoBloom) is the visual reference for highlight diffusion. Bevy provides the HDR bloom pass.
- [Textures.com](https://www.textures.com/) is the video’s material library reference. All surface detail here is generated locally. No third-party texture downloads or accounts are required.
