# An interplanetary RTS in Bevy

![A cyan courier above the Moon after a transfer from the planet](rts.png)

Run `cargo run --locked --example rts` from the repository root. Click on either world. A courier crosses to the selected site, then follows the rotating surface. Cyan indicates solid ground and orange indicates water. Click again during the transfer to redirect it.

The [example](../examples/rts.rs) uses a simple arc to preview an order. The game decides where ships may fly, where units may land and how to avoid obstacles. The library supplies the terrain, coordinates and environmental queries.

## Keep the right data in each frame

| Lifetime | Data | Why |
| --- | --- | --- |
| Save file or network order | Stable body ID, generation recipe and local unit direction | The destination survives rotation, translation and camera changes. Resolve IDs to current Bevy entities after loading. |
| One terrain revision | One `SurfaceSampler` per shared recipe and body kind | Plate sites and crater lookup tables can serve every unit. |
| One simulation tick | Weather frame, ocean state and transforms | Sample the same time for all units on that body. |
| One view | Camera, render layers and detail budget | Zoom and minimap changes leave orders intact. |

The spherical generator uses right-handed Bevy coordinates. Keep bodies at positive uniform scale, ideally one. In a large system, keep authoritative positions in a higher-precision game frame, subtract a common local origin in that frame and then convert to Bevy transforms. Rebase all rendered bodies, cameras and units together. The renderer and built-in gravity use single-precision positions.

## Issue an order

1. Use `camera.viewport_to_world(camera_transform, cursor)` to get a world ray. Restrict the query to player-visible destinations, including the game's fog-of-war rules.
2. For each candidate, call `body.map_hit(global_transform, ray)`. Choose the smallest hit distance. This targets the nominal sphere, so silhouettes and mountains can differ at close range.
3. Store the target's ID and `hit.direction`. The direction is already in rotating body space.
4. Resolve the order with `sampler.site(direction)`. Multiply `site.elevation` and `site.depth` by `body.radius` for game units. A moon crater can have negative elevation and still be dry.
5. Place an attached unit at `site.local_position(body.radius, clearance)` as a child of the body root. For a free ship, transform that local point with the body's `GlobalTransform::transform_point`. Use propagated transforms after `TransformSystems::Propagate` when reading a moving hierarchy.

For ground movement along an unobstructed great circle, interpolate local directions and resample heights along the route.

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

Use the returned direction for the next tick. A navigation graph can score samples using water depth, local slope or `world.weather(seconds).sample(direction).storm`. Pin the generator version when replaying saved orders. Cross-platform bitwise lockstep is unverified.

## Integrate the simulation

- **Physics.** Put your rigid body, controller or collider on the root. The nominal radius is suitable for broad-phase checks. Use a local terrain collider or sample the terrain for precise landings. Mesh triangles, procedural heights and animated water can differ. Choose a single writer for transforms.
- **Gravity.** Optional `GravityPlugin` uses fixed-step pairwise acceleration for roots carrying `GravityMember`. Add `Velocity` for moving bodies. Keep members in a common coordinate system. For many ships, use your game's movement system. The pairwise solver scales quadratically and omits collisions.
- **Weather and water.** Set `SkySettings.animate = false` and supply game seconds when the simulation owns the clock. Reuse one `world.weather(seconds)` and `world.ocean(seconds)` per body per tick. Add the same tide sources to a CPU ocean prediction as the renderer uses. [Water units](water.md) are meters and seconds.
- **Regeneration.** Keep units on the body root, outside the visual meshes. Updating the recipe can replace those meshes. Refresh the gameplay sampler when geometry changes, including seed, sea level, relief, landform, roughness, frequency or lunar impacts. For many planets, spawn nearby visual bodies incrementally and store distant planets as simulation data. Initial meshes are synchronous.
- **Cameras.** Put `RenderLayers` on the root. Generated meshes follow the root's layers. Assign layers separately to game-owned units. Add `IgnoreTerrainLod` to the minimap camera. The nearest eligible active camera drives each body's close mesh. Set `LodSettings.levels = 0` to keep only base meshes.

## Next references

[API documentation](https://docs.rs/bevy-planet-engine) · [Terrain and physics](../GUIDE.md#add-to-a-game) · [Weather](weather.md) · [Water](water.md)
