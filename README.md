# Bevy Planet Engine

Generate a solar system from seeds, fly down to a coastline and query the same terrain from your game. Planets, moons and stars are ordinary Bevy entities. Your game owns the cameras, controls, physics and simulation clock.

[![Crate](https://img.shields.io/crates/v/bevy-planet-engine.svg)](https://crates.io/crates/bevy-planet-engine)
[![API documentation](https://docs.rs/bevy-planet-engine/badge.svg)](https://docs.rs/bevy-planet-engine)
[![Bevy 0.20](https://img.shields.io/badge/Bevy-0.20-326581)](https://bevy.org/)
[![MIT](https://img.shields.io/badge/license-MIT-207c63)](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/LICENSE)

[![A temperate planet and its cratered moon, generated with seed 42](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/system.png)](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/cinematic.md)

[API reference](https://docs.rs/bevy-planet-engine) · [RTS integration](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/rts.md) · [Viewer and controls](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md) · [Cinematic tour](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/cinematic.md)

## Put a planet in your game

For a Bevy 0.20 project, add the crate with `cargo add bevy-planet-engine@0.1.0`. To start from a blank project, use these dependencies.

```toml
[dependencies]
bevy = "0.20.1"
bevy-planet-engine = "0.1.0"
```

Register `PlanetPlugin` once after `DefaultPlugins`. Keep your existing 3D camera if you already have one. The plugin embeds its shaders and generates its own textures.

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PlanetPlugin))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn((Camera3d::default(), Transform::from_xyz(0., 0., 4.)));
            commands.spawn(Starfield);
            commands.spawn(CelestialBody::planet(42, 1., 1.));
        })
        .run();
}
```

The arguments are seed, radius and mass. For a custom planet, start with `Preset::Lagoon.world(42)`, edit its profile, then pass it to `CelestialBody::new(BodyKind::Planet(recipe), radius, mass)`. The prelude exposes the generator as `PlanetWorld` so you can keep Bevy's `World` in scope.

## Build an interplanetary game

[![Coastline under a moving cloud deck](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/weather-coast.png)](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/weather.md)

| Game task | Engine API |
| --- | --- |
| Select a destination | Call `map_hit` for each body and keep the nearest positive hit. |
| Place a base | Cache `body.sampler()`, query `site(direction)` and check depth and elevation. |
| Follow a rotating world | Parent game objects to the root with `ChildOf` and use `site.local_position`. |
| Budget several views | Set `LodSettings`, use `RenderLayers` and mark minimaps with `IgnoreTerrainLod`. |
| Run your own simulation | Drive `SkySettings.seconds`, sample weather and control transforms. `GravityPlugin` is optional. |

The [courier example](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/examples/rts.rs) takes click orders on two rotating bodies. The [integration guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/rts.md) covers coordinates, rebuilding, physics boundaries and precision for large maps. Map picks use the nominal sphere. Use displaced terrain colliders for close interactions.

## Explore the generators

| [Frozen](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) | [Volcanic](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) | [Lagoon](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-a-planet) |
| --- | --- | --- |
| ![Glaciers](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/frozen.png) | ![Calderas](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/volcanic.png) | ![Island chains](https://raw.githubusercontent.com/dmoore-dwmmholdings/bevy-planet-engine/main/docs/lagoon.png) |

- [Atmosphere and weather](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/weather.md) include moving pressure systems, three cloud layers, storm towers and rain.
- [Water](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/water.md) connects wave spectra, tides and drainage to CPU queries.
- [Stars](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/stars.md) expose temperature and activity. Moons use seeded crater fields.
- [Flat 3D](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/flat.md) streams a terrain grid with collider data. [Side view](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/docs/landscape.md) shares ground segments with gameplay.

## Run the examples

From a [source checkout](https://github.com/dmoore-dwmmholdings/bevy-planet-engine), use a recent stable Rust toolchain and a native GPU with Bevy renderer support. Development has been tested on Windows with Rust 1.99.1 and Bevy 0.20.1.

| Command | Experience |
| --- | --- |
| `cargo run --locked --example rts` | Click a planet or moon to redirect a courier |
| `cargo run --locked --example minimal` | Minimal host with its own camera |
| `cargo run --locked -p cinematic` | Twelve-shot tour with animated weather |
| `cargo run --locked -p sandbox -- --editor` | Generate planets and build a solar system |
| `cargo run --locked -p planet-viewer` | Inspect terrain, water, biomes and lighting |
| `cargo run --locked --example flat` | Fly or walk over streamed terrain |
| `cargo run --locked --example landscape` | Side-scrolling terrain and sky |

The library works with Bevy 0.20.1 and compatible 0.20 releases. Initial mesh generation is synchronous. Start with modest subdivisions and stage large systems over several frames. See the [full guide](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md) for tuning, captures and design references.

## License and credits

[MIT](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/LICENSE) © 2026 Dawson Moore. Inspired by Sebastian Lague's [Coding Adventure on procedural moons and planets](https://www.youtube.com/watch?v=lctXaT9pxA0). The [research notes](https://github.com/dmoore-dwmmholdings/bevy-planet-engine/blob/main/GUIDE.md#design-references) credit the techniques behind the engine.
