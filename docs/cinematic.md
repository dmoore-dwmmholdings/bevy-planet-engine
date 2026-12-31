# Cinematic tour

Run `cargo run --locked -p cinematic` from the repository root. The tour takes two minutes, from the first view of the daylight hemisphere to the final pullback with the Moon and Sun in frame. It loops automatically.

Press **Space** to pause or resume, or use **←** and **→** to change shots. When you jump to a different time, the weather and the rotation of each world follow the camera's clock.

![Twelve frames in playback order, left to right](cinematic.png)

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

## Depth and scale

![The wide shot at 115 seconds](cinematic-wide.png)

The [cinematic stage](../demos/cinematic/src/main.rs) puts the Moon about 21 planet radii from the planet's center and the Sun about 100 radii away. The Moon's radius is 0.273 and the Sun's is 4.6 in those units. This compressed scale keeps all three discs readable in a 42° vertical field of view. The wide shot is framed for the default 1440 × 900 window. The sandbox has its own positions and sizes.

Compare the coast, the flight between layers and the storm. The coast camera flies at 0.012 planet radii above sea level, beneath the default cloud base. At 60 seconds the camera flies at 42.5/70 of the resolved atmosphere height, just above fair-weather cumulus. Storm towers can rise through that gap. The [weather notes](weather.md#planetary-cloud-layers) cover altitudes, wind and independent layer controls.

## Seek and capture

```sh
cargo run --locked -p cinematic -- --time 50
cargo run --locked -p cinematic -- --time 75 --capture target/storm.png
cargo run --locked -p cinematic -- --capture 'target/tour-{shot}.png'
```

The last command pauses at each midpoint and writes `tour-01.png` through `tour-12.png` in one run. Supply a nonzero `--time` to use that offset modulo ten seconds for every shot. Use an existing output directory. Capture exits after the final PNG is saved.
