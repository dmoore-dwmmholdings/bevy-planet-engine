# Terrain deformation for the RTS

## Implementation plan

1. Keep planet generation and drainage immutable. Layer body-local, spatially indexed impacts over the bed. Test the cross section, water, overlapping hits, slope probes and collision triangles independently of the camera.
2. Use the same impacts on the existing terrain vertices after detail morphing. Check the displayed triangle index against that displacement. Shade smaller marks and continuous tread segments at pixel resolution. Bound the transient history and let the simulation advance wear from local weather.
3. Add a seekable desert crossing to the cinematic. Show the strike, displaced soil, the vehicle descending and climbing, and the paired tracks under grazing light. Inspect captures before and after the hit.
4. Measure queries, packing and frame intervals, document integration limits and run the workspace checks.

## Why this split

The [Cape Town deformation study](https://pubs.cs.uct.ac.za/id/eprint/740/) compares fragment detail with tessellation. [Geometry clipmaps](https://hhoppe.com/proj/geomclipmap/) and [GPU terrain rendering](https://hhoppe.com/proj/gpugcm/) motivate reusing geometry across camera motion. Here the existing spherical refinement rings already do that job. Avoid remeshing for each wheel contact.

[Vehicle tracks on soft terrain](https://hero.epa.gov/reference/2668279/) and [drift-diffusion deformation](https://diglib.eg.org/items/fa4da1ef-6250-4bd7-8c21-a7ecbb4059f5) address the shape of displaced soil. [Project Chrono](https://api.projectchrono.org/vehicle_terrain.html) shows how to localize soil work around contacts. We use continuous swept footprints with depressed centers and raised shoulders. A full soil and traction solver would require vehicle loads, slip and soil parameters the engine does not own.

[NASA's synthetic terrain work](https://ntrs.nasa.gov/api/citations/20210009900/downloads/Synthetic%20Lunar%20Terrain%20-%20irg%20mini%20talk.pdf) and [crater profile research](https://agupubs.onlinelibrary.wiley.com/doi/full/10.1002/2014JE004746) separate cavity, rim and ejecta. Use those as visual cues. Gameplay specifies the dimensions directly. These are art-directed shapes, without a blast or material simulation.

## RTS handoff

Run `cargo run --locked --release -p cinematic -- --time 120` and watch through 130 s. [The replay](../demos/cinematic/src/crossing.rs) uses one continuous path and samples the bed at six supports. The vehicle bridges the lip, pitches down into the cut and climbs back out. Its travel is scripted. The game owns drive forces, suspension, weapon events and route choice.

![Two belts leave tracks across a fresh crater in the desert](deformation.png)

### Apply damage in the simulation

Put `Deformation::default()` on each participating `CelestialBody` root. Keep the matching `SurfaceSampler` alongside your world state. The same API runs headless. Use one fixed tick order for all peers.

1. Convert a confirmed ground hit to a unit direction in the rotating body's frame. For a world-space point, apply the inverse root transform, then normalize. A reference-sphere click alone can miss displaced ground.
2. Choose the class of damage in the weapon definition. Set depth to zero for a shaded impact. A positive depth changes the bed immediately. Use physical size relative to wheelbase, collision resolution and relevant slope limits when making this choice.
3. Apply accepted strikes before movement. Sample the new height and slope along the entire swept path of the vehicle. Invalidate routes and collision tiles that intersect the hit's `reach()`, allowing extra space for the unit footprint. Neighboring movement should see the change on the same tick. Batch collider replacements at a physics step boundary. Avoid leaving the old collider beneath a new depression.
4. Emit one swept segment per belt from the last ground contact to the new contact. Accumulate the actual chord length independently per belt. Skip airborne travel and reset the previous contact after a teleport. A continuous path can be split into shorter segments. Sample more frequently during turns. Update wear on simulation time, for example every 0.25 s.

```rust
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

let world = PlanetWorld::default();
let base = world.sampler(Body::Planet);
let r = world.profile.physics.radius();
let mut layer = Deformation::default();
let hit = Impact { center: Dir3::Z, radius: 24. / r, depth: 6. / r };
assert!(layer.impact(hit));
let ground = layer.site(&base, hit.center);
let bed_m = ground.elevation * r;
let support = layer.probe(&base, hit.center, 2. / r).unwrap();
let collider = layer.collision_patch(&base, Quat::IDENTITY, 48. / r, 32).unwrap();

let next = Dir3::new(Vec3::new(1. / r, 0., 1.)).unwrap();
assert!(layer.track(hit.center, next, 0.65 / r, 0.));
let forecast = world.weather(42.);
layer.weather(0.25, |d| forecast.sample(d).precipitation);
```

The example uses reference directions. Check water depth before driving. Supply a local dust or wind intensity instead of precipitation, or take their maximum. The desert shot accelerates a scripted wind front. Dry prints last 120 simulation seconds at zero exposure and 8 seconds at full exposure. The shader shapes the tread, edges and chevrons with surface normals and color. Tracks and zero-depth hits leave collision, traction and passability unchanged.

### Physics and presentation

- Distances are in nominal body radii. At local scales use meters divided by `world.profile.physics.radius()`. Multiply a bed position by the scene body's radius before applying the root transform. `site.radius()` includes water. For tire contact use `*direction * (1. + site.elevation)`.
- `layer.site` and `layer.probe` are independent of cameras. Unmodified sampler methods continue to describe the original bake. For an external physics engine, `collision_patch` returns indexed triangles in body space. Its frame rotates +Z onto the patch center. Use a stable tile layout with matching edge samples. A 32-cell patch has 33 × 33 samples. If the grid is too fine for distinct, outward-facing triangles in single precision, the method returns `None`. Try fewer cells or a wider patch. Use direct probes for features smaller than a cell. `bed_mesh` is a full globe snapshot for offline use. No external physics or pathfinding dependency is included.
- Positive-depth strikes add a smooth bowl and a rim 19% as high as the cut is deep. The displaced soil tapers to zero at 1.6 radii from the hit. Overlapping offsets add in event order, limited to ±0.008 body radii. The bed under existing water changes with the local depth. Mean water levels and baked river paths stay fixed. There is no rerouting, spilling or sediment transport. Use `layer.surface(&base)` for live water and crossing queries. The original sampler still describes the bake.
- `PlanetPlugin` applies displacement to existing vertices after detail morphing. `TerrainLod::enable_ground_contacts` makes the displayed triangle index available after `TerrainRefinement`. It follows the same changes across pending mesh jobs. Use this for presentation and re-seat or remove affected scatter objects. The game owns blocker removal. Coarse triangles can bridge a small crater and ocean waves are excluded from triangle contacts. The fragment shader shades the finer relief. Check close and distant cameras before setting weapon thresholds.
- The overlay applies to spherical planets and moons. The flat terrain and 2D plugins are unchanged. Crater records and canopy coverage share binding 11. Treads use binding 14. Moving and weathering the tracks leave the crater buffer alone. Unchanged content reuses the upload. The terrain mesh and drainage bake remain untouched.

### Limits, saves and multiplayer

A strike accepts a radius of 0.000001–0.012 and a depth of 0–0.5 times that radius. Each body retains up to 32,768 physical impacts. Check the boolean return. A full physical log rejects further excavation and preserves existing ground. Cosmetic hits use a separate ring of 512 scars, replacing the oldest first. Track widths range from 0.000002 to 0.001. Segment lengths range from 0.0000001 to 0.002. The oldest stroke expires at 32,768 live segments per body. At 10 paired stamps per second, 100 moving vehicles fill that budget in about 16 seconds. Weather may remove strokes sooner. Use one `Tread` per belt to sample by distance.

Save the body ID, generator settings and version, plus `impacts()` in order with center XYZ, radius and depth. Replay accepted events once into a fresh layer on load or reconnect. Deduplicate event IDs in the game. Repeated hits intentionally stack. Quantize inputs consistently before applying events if peers require it. Verify simulation agreement on target platforms. Cross-platform bitwise determinism is untested. Optionally replay the separate `scars()` sequence for cosmetic damage. Tracks can be discarded or reconstructed from contact and exposure history. Clear the component when switching to a different world recipe. Keep these changes out of the base planet cache.

## Measurements

Run the CPU timing and fixed-view comparison from the repository root.

```sh
cargo test --locked --release --lib profile_deformation -- --ignored --nocapture
cargo run --locked --release --example planet_benchmark -- --contacts --deformation
```

These 0.2 measurements predate the split GPU buffers. The CPU test uses a moon with 1,024 impacts and 2,048 strokes. Across two local release runs, 100,000 samples at impact centers averaged 595–642 ns on the original bed and 744 ns with deformation. Rebuilding the 223,864-byte mark buffer took 176 µs on average over 100 iterations, excluding the driver upload. This deliberately dense test excludes a canopy mask. It measures reads and packing. When live ground contacts retain a snapshot, the first physical impact after publication copies the crater index. Batch impacts on the same tick to share that cost.

The history limits bound memory. They do not guarantee a frame time. Overlapping strikes can make a single pixel visit many records, and a large strike coarsens the shared impact grid. Profile concentrated fire separately from distributed impacts.

These frame timings predate the windowless benchmark runner in 0.3.0. Rerun both passes on the same build for comparisons.

The frame comparison holds a seed-42 desert view at 1440 × 900 offscreen with clouds disabled, ground contacts enabled and 122,977 extra terrain vertices. Each pass uses 45 warmup frames and 240 measured intervals. The second pass adds 16 physical craters and 1,024 tread strokes, advancing wear every sixth frame. No measured pass added a terrain mesh. Run 1 used a fixed impact grid. Run 2 used adaptive spacing. The final build also separates cosmetic and physical strike histories.

| Release run | Median ms | p95 ms | Max ms |
| --- | ---: | ---: | ---: |
| 1 · Base | 1.47 | 15.78 | 17.42 |
| 1 · Damage and wear | 1.26 | 15.78 | 17.20 |
| 2 · Base | 1.44 | 16.70 | 17.75 |
| 2 · Damage and wear | 1.11 | 17.02 | 17.79 |
| Final A · Base | 2.05 | 16.62 | 17.45 |
| Final A · Damage and wear | 3.40 | 16.65 | 20.07 |
| Final B · Base | 1.98 | 15.73 | 17.08 |
| Final B · Damage and wear | 1.14 | 15.80 | 17.43 |

Intervals include renderer pacing. The observed p95 differences of 0–0.32 ms cannot isolate GPU cost. Run 2 exceeded the 16.67 ms budget at p95. Final A ran alongside other workspace checks and had a 1.35 ms higher median with damage. Final B ran separately and the median difference reversed. Recheck moving cameras, heavy overlapping fire, concurrent canopy changes, collider replacement and full RTS unit loads on target hardware. The benchmark excludes the cinematic vehicle, shadow and debris.
