# Flat 3D worlds for Bevy

If you want to walk across a landscape that stretches to the horizon, start with a flat world. The ground extends along X and Z, with Y pointing up. As the camera travels, the renderer loads new terrain around it.

You can also sample heights without rendering anything or keep your existing level and add just the sky. A flat world shares the planet generator's climate, palette, wind and weather settings. Its seed produces a new landscape on the plane.

## Start the example

```sh
cargo run --locked --example flat
```

| Keys | Action |
| --- | --- |
| WASD | Move relative to the camera heading |
| Right mouse drag or arrow keys | Look around |
| Q / E | Descend / ascend in flight |
| Left Shift | Move faster |
| F | Switch between flight and following the ground |
| 1 through 6 | Temperate, desert, frozen, volcanic, fungal, lagoon |
| R | Generate the next seed |
| Space | Pause or resume clouds and water |

The [example](../examples/flat.rs) sets eye height to 1.8 units above the higher of ground and water when following the ground. It is a camera controller. A game can supply its own slope constraints, character movement, swimming and collision response.

| Lagoon | Fungal spires |
| --- | --- |
| ![Islands on a flat ocean](flat-lagoon.png) | ![Fungal mountains and glowing stone](flat-fungal.png) |

## Add it to a game

Follow the [installation instructions](../README.md#your-first-planet), then register `FlatTerrainPlugin` on its own. It embeds the shader. If you have a local checkout beside your project, you can also use `bevy-planet-engine = { path = "../bevy-planet-engine" }`.

```rust
use bevy::prelude::*;
use bevy_planet_engine::{FlatTerrainPlugin, FlatWorld, Preset};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, FlatTerrainPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(mut commands: Commands) {
    let mut scene = FlatWorld::new(Preset::Temperate.world(42));
    scene.terrain.world.profile.sky = 0x73bfff;
    scene.terrain.world.profile.clouds = 0.8;
    commands.spawn((
        Camera3d::default(),
        scene,
        Transform::from_xyz(0., 85., 160.).looking_at(Vec3::new(0., 0., -140.), Vec3::Y),
    ));
}
```

If the game owns a perspective `Camera3d`, insert `FlatWorld` on that entity. Removing it releases the generated scenery. Give independent cameras disjoint `RenderLayers`. The plugin supplies no input bindings or physics systems.

* **Sky only.** Set `scene.radius = 0` to draw the sky around your existing scene. Set `scene.sun` to the world-space direction toward your light source. The sky and custom terrain shader use this vector directly. Light your own meshes with a matching directional light. Cloud shadows and terrain haze are local to the generated materials.
* **Clock.** Set `scene.animate = false` to drive `scene.seconds` from your game clock. Wind, weather speed, haze, cloud amount, sky color and atmosphere density come from `scene.terrain.world.profile`. The sun direction is independent of the animation clock.
* **Terrain.** Change `scene.terrain.world` at runtime to load a new world. Set `scene.trees = false` to replace the decorative conifers in temperate and frozen scenes with your own foliage.
* **Streaming.** The default radius of 4 loads a 9 by 9 grid around the camera. Each tile has 64 by 64 cells at a default spacing of 3 world units. Up to 12 background jobs run at once, nearest tiles first. Radius is capped at 10. `FlatPending` on the camera reports the number of tiles still being built. After a teleport or seed change, wait for it to settle before revealing the view if gaps during loading would be distracting.

## Gameplay and collision meshes

```rust
use bevy::prelude::*;
use bevy_planet_engine::{FlatTerrain, Preset};

let terrain = FlatTerrain::new(Preset::Temperate.world(42));
let xz = Vec2::new(-23.5, 81.);
let ground = terrain.sample(xz);
let feet = Vec3::new(xz.x, ground.height, xz.y);
let up = ground.normal;
let water_depth = ground.depth();
let tile = terrain.chunk(terrain.chunk_at(xz));
let collider_data = (tile.vertices, tile.triangles);
```

Use the same `FlatTerrain` value for queries and rendering. `with_spacing(1.)` reduces the spacing to one unit and correspondingly reduces the area covered by each tile. Negative coordinates use floor division. Vertices are in absolute game coordinates, including the underwater bed. Place triangle colliders at the origin. Build only the tiles needed by your physics simulation and recycle them as actors move. Rebuild them after seed, spacing, relief, roughness, frequency, terrain family or sea level changes.

Sampling interpolates the rendered triangle at any XZ, including outside the loaded view. It returns a face normal for gameplay. The lighting uses smoothed normals across tile boundaries. There is one surface height at each point. Caves and overhangs require separate geometry. The waterline is Y = 0. Water ripples and foam are visual, with one unit treated as one meter for wind waves. The spherical tide and river solvers are separate. Trees have no automatic colliders.

## Reproduce a view

The example accepts `--seed`, `--preset`, `--x`, `--z`, `--height`, `--yaw`, `--pitch`, `--time`, `--walk`, `--sky-only` and `--capture`. Angles are degrees. Height is an absolute Y value with a minimum clearance above the surface.

```sh
cargo run --locked --example flat -- --capture flat.png
cargo run --locked --example flat -- --preset fungal --height 140 --pitch -24 --capture fungal.png
```
