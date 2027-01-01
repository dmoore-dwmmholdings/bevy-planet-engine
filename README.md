# Bevy Planet Engine

Generate planets, moons and stars in Bevy. Start with a seed and a few settings, then explore the world from orbit or bring the camera down to the coast. You can also use the generator on its own to build a mesh or sample the terrain without opening a window.

[![Crates.io](https://img.shields.io/crates/v/bevy-planet-engine.svg)](https://crates.io/crates/bevy-planet-engine)
[![API documentation](https://docs.rs/bevy-planet-engine/badge.svg)](https://docs.rs/bevy-planet-engine)
[![Bevy 0.20](https://img.shields.io/badge/Bevy-0.20-326581)](https://bevy.org/)
[![MIT](https://img.shields.io/badge/license-MIT-207c63)](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/LICENSE)

[![A temperate planet and its cratered moon, generated with seed 42](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/system.png)](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/cinematic.md)

[API reference](https://docs.rs/bevy-planet-engine) · [Viewer guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md) · [Cinematic tour](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/cinematic.md) · [Examples](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/tree/main/examples)

## Interactive terrain in 0.4

Try the [convoy mission](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/interactive-terrain.md) from the source checkout with `cargo run --release --locked -p cinematic -- --convoy`. Redirect the column, strike the ground and watch it replan around the crater.

Use `layer.surface(&sampler)` for gameplay queries that account for battle damage. Reuse a `CollisionTile` for headless ground hits and a `GroundIndex` for picking displayed terrain. Each body can retain 32,768 physical strikes and 32,768 live tread strokes.

**Upgrading from 0.3.x** — The baked planet and scatter formats are unchanged. If you construct `material::Surface` directly, initialize its new `treads` handle with the same empty buffer as `rivers`. Custom shader forks need the updated binding 11 header and read-only tread storage at binding 14. The plugin handles both automatically.

## Upgrading from 0.2.x

- Regenerate BPEPLN04 planet caches. Version 0.3 writes BPEPLN05 because river paths and carved beds have changed.
- Keep a backup of saved scatter changes. The new placement rules use `scatter::VERSION == 2`. Migrate version 1 removals explicitly or start a new population. Loading an incompatible save leaves the current population intact.
- Games using custom surface shaders should update the climate uniform layout and apply the same displacement in the depth and normal prepasses. See the [verification guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#verify) for GPU checks.

## Upgrading from 0.1.x

Version 0.2 moves `radius_m` and `gravity_m_s2` from `profile.water` to `profile.physics`. Use `Some(9.81)` to retain the old fixed gravity, or `None` to derive gravity from radius. Convert stored cloud base values by dividing by 0.07. See the [weather guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/weather.md#atmosphere-height) for shell height and the [cursor lighting example](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/rts.md#reveal-terrain-under-the-cursor) for replacing shader patches.

## Your first planet

For a Bevy 0.20.1 project, run `cargo add bevy-planet-engine`. If you're starting from scratch, add both dependencies to `Cargo.toml`.

```toml
[dependencies]
bevy = "0.20.1"
bevy-planet-engine = "0.4.0"
```

Let's start with a chain of islands. The Lagoon preset gives you warm shallows and a turquoise sky. The seed determines where the islands form, so you can come back to the same coastline as you experiment.

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PlanetPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    let world = Preset::Lagoon.world(42);
    commands.spawn(CelestialBody::new(BodyKind::Planet(world), 1.0, 1.0));
    commands.spawn(Starfield);
    commands.spawn((Camera3d::default(), Transform::from_xyz(0.0, 0.0, 4.0)));
}
```

The last two arguments to `CelestialBody::new` set the radius and mass. The plugin builds the surface and atmosphere as children of that entity. You can move or rotate the whole planet with its `Transform`, just as you would any other Bevy entity.

If you already have a camera, keep it and omit the camera spawn above. The starfield is optional, too. The plugin embeds its shaders and generates its textures, so there's nothing to copy into your assets folder.

## A different sky over the same islands

![Shallow water around the islands of a Lagoon world](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/lagoon.png)

The preset is just a starting point. To see what the islands look like under a warmer sky, replace the `let world` line in `setup` with these three lines.

```rust
let mut world = Preset::Lagoon.world(42);
world.profile.sky = 0xffaa75;
world.profile.clouds = 0.25;
```

The sky turns peach and the clouds thin out, but the coastline stays put. Now try raising `world.sea_level` a little. As the water rises, low stretches of land disappear and a peninsula can become an island. You can watch this happen in the [viewer](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet).

Every preset derives atmosphere height from surface gravity. Set `world.profile.atmosphere_height = AtmosphereHeight::Explicit { height_m: 15_000. }` for a fixed ceiling or use zero for an airless planet. See [atmosphere height and cloud layers](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/weather.md#atmosphere-height).

For a bigger change, swap `Lagoon` for one of the other presets.

| [Frozen](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) | [Volcanic](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) | [Desert](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) |
| --- | --- | --- |
| ![Glaciers and polar seas](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/frozen.png) | ![Lava and calderas](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/volcanic.png) | ![Dunes and mesas](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/desert.png) |

## Sample the surface

You can ask how deep the water is at a particular point before you ever render the planet. Build a sampler once and reuse it for each direction you want to check.

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

let world = Preset::Lagoon.world(42);
let terrain = world.sampler(Body::Planet);
let site = terrain.site(Dir3::Z);
let depth_m = site.depth * world.profile.physics.radius_m;
```

The direction points out from the planet's center and turns with the planet. Depth measures the water column above the bed, including lakes and rivers. Dry ground and moons return zero. For the water height at a particular moment, see [waves and tides](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/water.md). You can also [sample the weather](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/weather.md#runtime-weather) at the same spot.

## Explore the examples

From a [source checkout](https://github.com/dmoore-dwmmholdings/bevy-planet-engine), run `cargo run --locked` to open the viewer. Press **G** to edit the planet, or scroll toward the surface and drag with the right mouse button to look toward the horizon.

| To try | Run from the repository root |
| --- | --- |
| [A planet and a star in a small Bevy app](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/examples/minimal.rs) | `cargo run --locked --example minimal` |
| Terrain-aware trees, brush and rocks | `cargo run --locked --release --example scattering -- --interactive` |
| Headless blocker queries and multiplayer replay checks | `cargo run --locked --release --example scatter_audit` |
| [Cinematic tour from the coast to Earthrise and a desert crossing](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/cinematic.md) | `cargo run --locked --release -p cinematic` |
| [Vehicle tracks and impact craters](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/deformation.md) | `cargo run --locked --release -p cinematic -- --time 120` |
| [Placing worlds in orbit](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#orbit-workshop) | `cargo run --locked -p sandbox -- --editor` |
| [A rolling landscape on a flat grid](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/flat.md) | `cargo run --locked --example flat` |
| [A side-scrolling world with an animated sky](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/landscape.md) | `cargo run --locked --example landscape` |

The [full guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md) covers camera controls, terrain detail, physics and capturing a view.

## Credits and license

Sebastian Lague's [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0) inspired this project. The [design notes](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-references) trace the techniques behind the terrain, craters and surface shading.

[MIT](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/LICENSE) © 2026 Dawson Moore.
