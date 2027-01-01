# Cinematic tour

Run `cargo run --locked --release -p cinematic` from the repository root. The tour runs for 130 seconds and ends with a tracked vehicle crossing a fresh crater. It loops automatically.

Press **Space** to pause or resume, or use **←** and **→** to change shots. When you jump to a different time, the weather and the rotation of each world follow the camera's clock.

Run `cargo run --locked --release -p cinematic -- --convoy` for the [interactive river crossing](interactive-terrain.md). It has its own controls and fixed simulation clock. The original seekable desert crossing remains shot 13 of the tour.

## Playback quality

Interactive playback uses the fast cloud shader and renders up to roughly one million pixels without multisampling. The scene scales to the window, preserving its aspect ratio. The tradeoff is softer edges and more grain in thin clouds. Vehicle contact, terrain detail settings, weather and replay timing are unchanged.

Use `--native` for full-resolution rendering with multisampling and volumetric cloud self-shadowing. PNG capture uses this mode by default. Add `--preview` to capture at the interactive render resolution.

```sh
cargo run --locked --release -p cinematic -- --native
cargo run --locked --release -p cinematic -- --preview --time 75 --capture target/preview.png
```

![The first twelve shots in playback order, left to right](cinematic.png)

| Start | Camera path |
| --- | --- |
| 0 s | Approach the daylight hemisphere of the temperate planet. |
| 10 s | Cross the limb above the highest clouds. |
| 20 s | Follow a coastline below the low cloud base. |
| 30 s | Move in toward the Sun's photosphere and corona. |
| 40 s | Orbit past craters near the Moon's day–night boundary. |
| 50 s | Climb above the lunar horizon to see Earthrise. |
| 60 s | Fly above the low clouds and below the middle layer. |
| 70 s | Follow the eye of a rotating storm on the day side. |
| 80 s | Approach a planet with the Fungal palette. |
| 90 s | Skim its mountain ranges. |
| 100 s | Watch the Sun emerge from behind the temperate planet. |
| 110 s | Pull back with the Sun, planet and Moon in the same frame. |
| 120 s | Follow a tracked vehicle through a fresh impact on a desert planet. |

## Desert crossing

Run `cargo run --locked --release -p cinematic -- --time 120`. An incoming shell hits at 121.8 s. The vehicle descends, pitches up the far wall and leaves tread impressions through the bowl. A smaller round hits at 128.45 s. The last seconds compress weather time to show wind filling older tracks. Jumping backward rebuilds the replay, including the strike history and tread spacing.

![The vehicle climbing the lip, with two tread trails through the crater](deformation.png)

The [RTS integration notes](deformation.md) cover the different effects on collision, contact and rendering. The [scene](../demos/cinematic/src/crossing.rs) exaggerates unit scale for readability.

## Depth and scale

![The wide shot at 115 seconds](cinematic-wide.png)

The [cinematic stage](../demos/cinematic/src/main.rs) puts the Moon about 21 planet radii from the planet's center and the Sun about 100 radii away. The Moon's radius is 0.273 and the Sun's is 4.6 in those units. This compressed scale keeps all three discs readable in a 42° vertical field of view. The wide shot is framed for the default 1440 × 900 window. The sandbox has its own positions and sizes.

Compare the coast, the flight between layers and the storm. The coast camera flies at 0.012 planet radii above sea level, beneath the default cloud base. At 60 seconds the camera flies at 42.5/70 of the resolved atmosphere height, just above fair-weather cumulus. Storm towers can rise through that gap. The [weather notes](weather.md#planetary-cloud-layers) cover altitudes, wind and independent layer controls.

## Seek and capture

```sh
cargo run --locked --release -p cinematic -- --time 50
cargo run --locked --release -p cinematic -- --time 127.35 --capture target/crossing.png
cargo run --locked --release -p cinematic -- --time 75 --capture target/storm.png
cargo run --locked --release -p cinematic -- --capture 'target/tour-{shot}.png'
```

The last command pauses at each midpoint and writes `tour-01.png` through `tour-13.png` in one run. Supply a nonzero `--time` to use that offset modulo ten seconds for every shot. Use an existing output directory. Capture exits after the final PNG is saved.

## Measuring playback

```sh
BPE_TOUR_BENCH=120 cargo run --locked --release -p cinematic
BPE_TOUR_BENCH=24 cargo run --locked --release -p cinematic -- --native
```

Keep the same window size for both runs. The benchmark advances each shot in 1/60 s steps from four seconds in, discards 18 warmup intervals, then samples the requested number of frames (10–300). It reports elapsed frame times in milliseconds, waits for GPU work each frame, and checks the 3D image after each segment. These measurements cover steady rendering. They exclude startup, cuts and readback, and do not measure how many frames the display presented. Normal playback skips the GPU wait and readbacks.

### Native rendering

Dense triangles can run the same expensive cloud calculation several times at a pixel near a triangle edge. In native mode the [air pass](../demos/cinematic/src/air.rs) evaluates it once per covered pixel after the scene resolves four-sample MSAA and before bloom. It reads the displaced ground depth and uses the same light, weather, relief and noise textures as the surface. The far sky still uses the original shell. This path assumes the tour's single perspective view and one visible cloudy planet. The standard forward shader handles the scene while the pipeline compiles.

The [shader](../src/surface.wesl) rejects samples outside cloud envelopes and storm ranges, skips self-shadowing in complete darkness and evaluates four independent solar samples together. Full quality keeps the same 24–84 view steps, six cloud shadow taps, five atmospheric light samples and close-range noise layers. There is no temporal reuse or cloud upscaling. At silhouettes the pass estimates the covered depth from foreground samples, so edge colors can differ from forward shading.

The following measurements predate 0.3.0. On an Apple M5 Pro using Metal at 2880 × 1714, two release builds sampled 24 intervals at the same times in each shot. Across all 312 intervals, mean frame time fell from 75.1 to 43.3 ms (13.3 to 23.1 fps). A 60 fps frame needs 16.7 ms. Dense cloud views still exceed that budget.

| Shot | Previous native fps | Optimized native fps |
| --- | ---: | ---: |
| Daylight planet | 7.4 | 15.0 |
| Upper limb | 9.1 | 13.7 |
| Coast | 15.8 | 21.3 |
| Sun | 113.6 | 113.0 |
| Moon | 120.1 | 120.5 |
| Earthrise | 17.3 | 46.8 |
| Between layers | 9.0 | 14.1 |
| Storm | 6.9 | 11.0 |
| Fungal planet | 12.6 | 26.6 |
| Fungal mountains | 15.9 | 24.7 |
| Sunrise | 10.6 | 23.7 |
| Wide view | 13.0 | 30.0 |
| Desert crossing | 41.7 | 45.7 |

For an image check, each build captured the 13 shot midpoints at native resolution with the same seeds. In every pair, over 99.9% of RGB channel values were within two levels on an 8-bit scale. The largest single-channel difference was 65. This check covers still frames and cannot detect flicker during motion.

In an earlier, separate 120-frame run, preview mode at 1312 × 781 averaged 57.7–60.2 fps per shot. Three of its 1,560 intervals exceeded 33.33 ms. Display pacing and GPU load can vary between runs.
