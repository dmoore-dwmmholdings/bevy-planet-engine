# Example · An interplanetary RTS in Bevy

A courier leaves a planet for a spot on its moon. While the courier is in flight, the moon keeps turning. How do you make sure the courier arrives over the crater you clicked?

Run the [courier example](../examples/rts.rs) from the repository root.

```sh
cargo run --locked --example rts
```

Click either world to send the courier there. Click again in midair to change its destination. The marker turns cyan over dry ground and orange over water. Leave it on the moon for a few seconds and watch it follow the surface.

![The cyan courier above its landing site on the Moon](rts.png)

## Reveal terrain under the cursor

**Upgrading from 0.1.1 to 0.2.0.** The lighting code in `surface.wesl` has changed. When upgrading, remove the flashlight shader patch and its terrain `MeshTag` system together. Register this system with `.add_systems(Update, follow_cursor)` after adding `PlanetPlugin`.

```rust
use bevy::{prelude::*, window::PrimaryWindow};
use bevy_planet_engine::SurfaceLight;

fn follow_cursor(window: Single<&Window, With<PrimaryWindow>>, mut light: ResMut<SurfaceLight>) {
    light.cursor = window.physical_cursor_position();
}
```

The light starts off. Passing `None` turns it off again. Use physical pixels from the top left of the render target, including any viewport offset. Keep using the output resolution when Bevy renders the main pass at a lower resolution. All planet views share this resource. The renderer uses the existing per-frame uniform update, so cursor motion leaves mesh and material handles alone.

The defaults give a radius of 10% of viewport height, capped at approximately 0.15 planet radii using the local pixel footprint. The beam stays at 55% of direct sunlight through the inner 55% of its radius, then fades smoothly. Daylight suppresses it. The beam reveals relief and water colors visually. Your game still controls unit visibility and picking.

For cheaper clouds from orbit, insert `bevy_planet_engine::CloudQuality::Fast` as a resource. This uses ten view samples, estimates interior shading from local density and samples each enabled cloud layer once for ground shadows. Expect more grain and less depth in the clouds. `CloudQuality::Full` remains the default. `SkySettings.clouds = false` disables both modes.

## Restoring scatter changes in 0.3

Generator version 2 keeps samples just inside their owning cell, including at cube-face edges. Keep the original `Slot.cell` as the owner. Check `PopulationRecipe::fingerprint()` when restoring changes or joining a multiplayer game. A 0.2 removal log returns `RestoreError::Incompatible`. Preserve the original save and validate each removal against the regenerated population before migrating it.

The host must confirm that an object exists and can be removed. Peers can apply that trusted event with `Population::apply_removal` before loading the cell. The receiver checks the body, cell, layer and slot bounds without repeating floating-point placement. Run `cargo run --locked --release --example scatter_audit` to check replay and blocker queries.

## Remember a place on a moving world

A point in scene coordinates is already out of date by the time the courier arrives. Instead, the example stores the body and a direction from its center. Imagine drawing a line from the moon's core through the crater. That line turns with the moon, so the direction stays the same in the moon's own coordinates.

When you click, the example uses `Camera::viewport_to_world` to cast a ray through the cursor. Each body's `map_hit` returns the distance to its reference sphere and a direction in local coordinates. The closest hit wins. In a game with fog of war, filter out destinations the player can't see before you compare the hits.

The reference sphere works well at this scale. If you're picking a spot on the near side of a mountain, use a raycast against the displaced mesh to follow its silhouette.

## Follow the destination

Each frame, the courier looks up the destination with `sampler.site(direction)`. The site tells you the elevation of the ground and the depth of the water in fractions of the body's radius. A crater can lie below the moon's nominal radius and still be dry, so check `depth` when you need to know whether there's water.

The example calls `site.local_position(body.radius, clearance)` to leave a little space above the surface. For a building fixed to the ground, use that position as the translation of a child of the body. The courier flies independently, so it needs the destination in world coordinates. The example uses the body's own transform because both worlds are roots. For a nested body, use `GlobalTransform::transform_point` after `TransformSystems::Propagate`.

The flight is a simple arc that shows where the order leads. Your movement system decides which routes are safe and where a craft can land.

## React to weapons and vehicles

Attach `Deformation` to a planet or moon. Use `layer.site(&terrain, direction)` in place of `terrain.site(direction)` for units crossing damaged ground. Read the [RTS handoff](deformation.md) for terrain contacts, localized collision updates, tread wear, save state and performance measurements.

For live ford, draft and depth checks use `layer.surface(&terrain)` after applying the current tick’s impacts. Keep a `CollisionTile` per active region for terrain raycasts. See the [convoy mission](interactive-terrain.md) for the update order, local A* routing and failure handling.

## Travel along the ground

To move across one world, interpolate along the shortest arc between two directions and sample the terrain under each new position. This step assumes the route is clear.

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

fn step(
    terrain: &SurfaceSampler,
    radius: f32,
    from: Dir3,
    goal: Dir3,
    travel: f32,
) -> SurfaceSite {
    let distance = terrain.site(from).arc_distance(goal, radius);
    if distance <= travel.max(0.) {
        return terrain.site(goal);
    }
    terrain.site(from.slerp(goal, travel.max(0.) / distance))
}
```

Pass the returned direction into the next step. If the route needs to go around water or steep slopes, use those samples to assign travel costs in your navigation graph. You can also factor in storms with `world.weather(seconds).sample(direction).storm`.

## From two worlds to a solar system

**Share terrain data.** One `SurfaceSampler` can serve every unit on a world. Refresh it when you change the terrain, including the seed, sea level, relief, landform, frequency, roughness or lunar impacts. Keep units attached to the body itself so rebuilding the visual mesh leaves them in place. Generating the initial mesh takes place synchronously, so it helps to bring nearby worlds into view gradually.

**Keep a common clock.** If the simulation controls time, turn off `SkySettings.animate` and supply `SkySettings.seconds` yourself. Calculate the weather and ocean once per body per tick. For tides, give the CPU model the same moon and star positions and mass ratios the renderer uses. The [water guide](water.md) explains the conversion to meters.

**Choose what moves each body.** The optional `GravityPlugin` attracts bodies in pairs. Add `GravityMember` to a stationary source and give moving bodies a `Velocity` as well. Cost grows quadratically with the number of participants. The solver leaves collisions to you, so a large fleet may be better served by your own movement and physics systems.

**Separate the views.** The closest eligible camera drives surface refinement. Put `IgnoreTerrainLod` on the minimap camera to leave that decision to the main view. Generated meshes inherit the body's `RenderLayers`. Assign layers to your own units separately.

**Save a destination.** Store a stable body ID, generation settings and a local direction. Resolve the ID to a new Bevy entity when you load the game. Pin the generator version for replays. Cross-platform bitwise lockstep hasn't been verified.

At astronomical distances, keep positions in a higher-precision coordinate system. Subtract a common origin before converting them into Bevy's single-precision transforms. Shift the cameras, bodies and units together so a click still lines up with the world on screen.

[API reference](https://docs.rs/bevy-planet-engine) · [Terrain and physics](../GUIDE.md#add-to-a-game) · [Weather](weather.md) · [Water](water.md)
