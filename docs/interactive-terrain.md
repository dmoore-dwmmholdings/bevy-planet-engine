# Interactive terrain in 0.4

## Play the convoy mission

Run the following from the repository root. The demo is in the cinematic workspace package.

```sh
cargo run --release --locked -p cinematic -- --convoy
cargo run --release --locked -p cinematic -- --convoy --native --time 14.4 --capture target/convoy.png
```

Watch one 32-second run first. Four tracked vehicles travel to the cyan ring. The depth poles mark the surveyed ford. After the lead vehicle crosses, a shell hits the planned route at 12.3 seconds. Watch the route change around the crater. A passing shower accelerates tread wear. The original cinematic tour is unchanged.

![The column takes a new route around the impact as rain begins](convoy.png)

| Control | Action |
| --- | --- |
| Left click | Issue a new destination inside the surveyed area. A valid order takes over from the automatic mission. |
| Right click | Fire at the picked terrain. Fire too close to the column is refused. |
| F | Fire ahead of the lead vehicle. |
| Tab | Cycle between follow, wide survey and close pursuit. |
| Space | Pause or resume. The simulation clock also controls rain and impact timing. |
| R | Clear the battlefield and restart the automatic run. |

The example uses a 160 × 160 cell tangent grid with 10 m spacing. It inflates hazards for the chassis, avoids tree stands and rejects deep water, steep ground and unsurveyed crossings. A* searches when an order or terrain edit requires a new path. Followers reuse the leader's trail. This is a local formation example. Sharp reversals, collisions between vehicles, dynamic suspension and global pathfinding are outside its scope. The shower is scripted and supplies local exposure to the tread simulation.

## Integrating the surface

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

let base = PlanetWorld::default().sampler(Body::Planet);
let mut damage = Deformation::default();
let mut tile = CollisionTile::new(damage.surface(&base), Quat::IDENTITY, 0.004, 64).unwrap();
let before = damage.revision();
let ray = Ray3d::new(Vec3::Z * 1.1, Dir3::NEG_Z);
if let Some(hit) = tile.raycast(ray, 0.2) {
    let p = Dir3::new(hit.point).unwrap();
    assert!(damage.impact(Impact { center: p, radius: 0.001, depth: 0.0003 }));
    let current = damage.surface(&base);
    let edit = damage.changes_since(before).unwrap()[0];
    let point = current.site(p);
    let water = current.water_at(p);
    assert_eq!(water.depth_m, point.depth * current.physical_radius());
    if tile.refresh(current).unwrap() > 0 {
        let collider = tile.mesh();
        // Queue this replacement at the next physics step boundary.
    }
}
```

Apply physical hits before movement. Each consumer keeps its own revision. Expand `Impact::reach()` by the unit footprint when invalidating routes. A missing change history means the layer was replaced. Refresh tiles even after a reset. If refresh returns `None`, rebuild before using that tile again. A fresh tile is also required for a different world recipe.

Tile coordinates use the rotating body's local axes. Divide local ray origins and ranges by the scene radius. Directions are normalized. Collision rays hit the sampled bed, including under water. For an orbit camera use `GroundIndex::raycast` after terrain refinement with the current local eye and ray. This follows the displayed mesh and excludes wave and river overlays. Coarse triangles may bridge a small crater. Use direct live site and support queries for features finer than a collision cell.

Use `surface.crossing` and `surface.navigable` to check changed beds under the original flow network. The engine does not reroute rivers or run a flood simulation. Save physical impacts in event order as described in the [deformation guide](deformation.md). Revision cursors are local to a running process.

## Reproduce measurements

```sh
cargo test --locked --release -p bevy-planet-engine --lib profile_full_histories -- --ignored --nocapture
cargo test --locked --release -p cinematic convoy -- --nocapture
BPE_CONVOY_BENCH=1 cargo run --locked --release -p cinematic -- --convoy
BPE_CONVOY_BENCH=1 cargo run --locked --release -p cinematic -- --convoy --native
```

The benchmark waits for initial mesh and water jobs and 45 warm-up frames. Each of the 450 intervals covers four fixed simulation ticks. It includes window pacing and verifies that a physical strike occurred and the column arrived. It does not isolate GPU execution time or count presented frames. Compare the same resolution, backend and playback mode.

On an Apple M5 Pro under Metal, the following release runs used the same 30-second simulation and ran sequentially without concurrent builds. All timings are milliseconds. Frame pacing varies between runs.

| Scene target | Median | P95 | P99 | Maximum | Impact interval | Intervals over 33 ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Preview, 1312 × 781 | 8.37 | 16.84 | 25.75 | 26.30 | 8.10 | 0 |
| Native, 2880 × 1714 | 35.39 | 74.36 | 166.44 | 381.72 | 41.63 | 386 |

Native mode retained full clouds and four-sample MSAA. The longest interval occurred at 22.27 seconds, well after the impact. Its cause is unresolved. A separate trial with the tour's atmospheric resolve increased the median from 48.07 to 50.23 ms on this route, so the convoy uses forward shading. Dense cloud and terrain views still exceed the 16.67 ms budget.

The full-history stress check fills the physical and cosmetic tread budgets on a single body. On an Apple M5 Pro one release run packed 32,768 craters into 2,752,600 bytes in 2.68 ms. Packing 32,768 live tread segments took 1.20 ms on average over 50 runs and produced 2,250,744 bytes. These are CPU packing costs for a distributed pattern. They exclude driver uploads, GPU shading and copy-on-write snapshots held by ground contacts. Concentrated impacts still increase per-sample work. The physical history remains bounded. Check the return value of `impact` and preserve accepted strikes.

## Plan and evidence

1. Give gameplay one borrowed view of the immutable sampler and the live impact layer. Derive water depth, support and crossing checks from the changed bed. Retain the baked drainage graph.
2. Publish local impact bounds with independent cursors. Keep fixed collision tiles in body coordinates. Cache the unmodified samples, refresh only overlapping regions and intersect the actual collision triangles for pointer and shell hits.
3. Separate vehicle stroke updates from persistent excavation uploads. Keep tread packing independent of the number of old impacts. Test saturated histories and weather expiry.
4. Build a playable convoy in the native cinematic app. Use the existing vehicle, terrain lighting and camera conventions. A small route planner belongs to this demonstration. The engine exposes the surface data needed by other planners.
5. Check frame intervals and simulation costs separately. Test repeated impacts, reset, missed shots, unreachable orders, a crossing and an end-to-end convoy arrival.

## Design choices

[Crause, Flower and Marais](https://pubs.cs.uct.ac.za/id/eprint/740/) motivate separating visible detail from geometry. Keep cosmetic tread marks out of the physical change log. [Losasso and Hoppe](https://www.hhoppe.com/proj/geomclipmap/) and the [GPU clipmap implementation](https://developer.nvidia.com/gpugems/gpugems2/part-i-geometric-complexity/chapter-2-terrain-rendering-using-gpu-based-geometry) motivate local updates to regular grids. Collision tiles stay fixed to the rotating body so moving the camera cannot alter a simulation result.

[Amanatides and Woo](https://www.eecs.yorku.ca/~amana/research/grid.pdf) describe efficient traversal of uniform voxels. Here the vertices lie on a curved, displaced patch. Use bounds around blocks of triangles to reject work, then [Möller–Trumbore intersections](https://doi.org/10.1080/10867651.1997.10487468) in double precision. Exercise edges and vertices explicitly in light of [Woop, Benthin and Wald](https://jcgt.org/published/0002/01/05/). The accuracy contract is the collision mesh at the chosen sampling density.

[Theta*](https://s.aaai.org/Papers/JAIR/Vol39/JAIR-3912.pdf) motivates testing clear shortcuts between grid nodes. [D* Lite](https://idm-lab.org/bib/abstracts/papers/aaai02b.pdf) reuses prior search work after local changes. Start with bounded A* and reuse the terrain cache. Reserve incremental graph search for larger maps where the search itself dominates.

## Convoy flow

A column leaves the west bank, crosses a generated river, encounters incoming fire and finds another route to the extraction marker. A rain front erases treads. The player can change the destination or strike the ground, pause and inspect the crossing, switch camera distance and restart. Show the current order and route directly over the scene. If a destination is unreachable, keep the column safe and allow another order.
