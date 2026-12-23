# Side-view terrain for Bevy

In a side view, the ground is a line you can follow from left to right. Give `Landscape2d` an X coordinate and it returns the height and slope of the same ground you see on screen. The landscape uses the 3D generator's seeded noise, climate settings and colors, with its own terrain profile along the X axis.

## Add the renderer to a game

Use the Bevy 0.20 dependencies from the [main integration guide](../README.md). With a local checkout alongside your game, the engine dependency is `bevy-planet-engine = { path = "../bevy-planet-engine" }`.

```rust
use bevy::prelude::*;
use bevy_planet_engine::{Landscape2d, Landscape2dPlugin, Preset};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, Landscape2dPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    let mut world = Preset::Temperate.world(42);
    world.profile.sky = 0x67baff;
    world.profile.weather.wind = 0.8;
    let scene = Landscape2d::new(world);
    commands.spawn((Camera2d, scene, Transform::from_xyz(0., 150., 0.)));
}
```

If your game already has a camera, insert the component on it. The plugin adds a background mesh as a child and embeds the material shader. It leaves input, camera motion, gravity and collision handling to your game. Removing the component removes the mesh. Use an upright, unscaled orthographic camera. Pan by moving its transform and zoom via the orthographic projection scale. Give independent cameras disjoint `RenderLayers` so they see only their own backgrounds.

The panel sits near the far plane, behind ordinary sprites. The terrain, water and air are drawn together. Game actors render over that image, including while underwater or underground. Apply any actor tint, occlusion or buoyancy in your game.

## Query the ground without rendering

```rust
use bevy_planet_engine::{Landscape2d, Preset};

let scene = Landscape2d::new(Preset::Lagoon.world(123));
let ground = scene.sample(-32.5);
let feet_y = ground.height;
let slope_normal = ground.normal;
let submerged = ground.depth() > 0.0;
let left = scene.polyline(-128, 128);
let right = scene.polyline(0, 128);
assert_eq!(left.last(), right.first());
```

* Positions are Bevy units, with positive Y up. The waterline is Y = 0. `depth()` is the column of liquid above the bed at mean level. The animated waves are visual. Volcanic scenes have lava.
* The renderer and sampler interpolate the same points every two units. `polyline(first, count)` takes a signed grid index and a segment count. The first point is at `first * Landscape2d::STEP`. Feed the returned world-space points to a static polyline collider or your own movement system.
* Rebuild affected colliders after changing terrain, frequency, relief, roughness, seed or sea level. The two-dimensional surface has one height per X. Caves, overhangs, vegetation and distant mountain silhouettes have no collision geometry.
* `Ground2d` also exposes temperature and moisture from 0 to 1 for gameplay and spawning. Its normal points out of the ground and uses the right segment at a shared vertex.

## Lighting and weather

A day lasts 240 seconds by default. Set `day` to 0 for midnight, 0.25 for sunrise, 0.5 for noon or 0.75 for sunset. Each camera has its own clock, and `daylight_phase()` tells you where it is in the cycle.

To hold the light at sunset while the clouds and water keep moving, set `day = 0.75` and `day_length = 0.0`. For a replay, set `animate = false` and supply `seconds` yourself.

Edit `world.profile` at runtime. Sky color is packed sRGB. Density, cloud amount, haze and wind affect the sky and aerial perspective. Weather speed and drift drive the cloud field. The 2D atmosphere uses stylized sky gradients, drifting procedural clouds and haze between parallax layers. It does not simulate the 3D globe's storm tracks, river network or tidal forces.

## Try the interactive example

```sh
cargo run --locked --example landscape
cargo run --locked --example landscape -- --preset fungal --day 0.72
cargo run --locked --example landscape -- --seed 42 --x -225 --day 0.54 --guide
```

| Control | Action |
| --- | --- |
| A / D, W / S | Pan horizontally or vertically |
| Minus / equals | Zoom out or in |
| 1 through 6 | Temperate, desert, frozen, volcanic, fungal or lagoon |
| R | Advance the seed |
| T | Advance time of day by three hours |
| Space | Freeze or resume the clock |
| G | Place a small orange game sprite on the ground at the camera's X |

Append `--capture scene.png` after the argument separator to freeze the scene, write a PNG and exit. The full [example](../examples/landscape.rs) includes the controls and capture code.
