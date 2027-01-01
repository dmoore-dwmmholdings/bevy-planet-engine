#[path = "../../editor.rs"]
mod editor;
use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    post_process::bloom::Bloom,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use bevy_planet_engine::material::{Surface, atmosphere_mesh, rock_map};
use bevy_planet_engine::{
    Body, LodSettings, Preset, SurfaceSampler, TerrainLod, TerrainLodPlugin, World,
};
use bevy_planet_engine::{RiverPlugin, Rivers};

const MOON: Vec3 = Vec3::new(1.86, 0.46, -0.47);
const RADIUS: f32 = 0.355;
const SUBDIVISIONS: u16 = 190;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Focus {
    Pair,
    Planet,
    Moon,
}

#[derive(Clone, Copy)]
enum WaterView {
    Falls,
    Braid,
    Delta,
    River,
    Lake,
}

#[derive(Resource)]
struct Viewer {
    world: World,
    focus: Focus,
    yaw: f32,
    pitch: f32,
    tilt: f32,
    zoom: f32,
    levels: u8,
    water_view: Option<WaterView>,
    sun: f32,
    time: f32,
    clouds: bool,
    moving: bool,
    hud: bool,
    editor: bool,
    cache_dir: Option<std::path::PathBuf>,
    capture: Option<String>,
}
impl Default for Viewer {
    fn default() -> Self {
        Self {
            world: World::default(),
            focus: Focus::Pair,
            yaw: 0.0,
            pitch: 0.0,
            tilt: 0.0,
            zoom: 1.1,
            levels: 8,
            water_view: None,
            sun: -0.95,
            time: 0.0,
            clouds: true,
            moving: true,
            hud: true,
            editor: false,
            cache_dir: None,
            capture: None,
        }
    }
}
impl editor::Editable for Viewer {
    fn seconds(&self) -> f32 {
        self.time
    }
    fn world(&self) -> World {
        self.world
    }
    fn showing(&self) -> bool {
        self.editor
    }
    fn toggle(&mut self) {
        self.editor = !self.editor;
    }
    fn apply(&mut self, w: World) {
        self.world = w;
        if self.focus == Focus::Moon {
            self.focus = Focus::Planet;
        }
    }
}
impl Viewer {
    fn from_args() -> Self {
        let mut v = Self::default();
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .unwrap_or_else(|| panic!("missing value for {arg}"))
            };
            match arg.as_str() {
                "--preset" | "--palette" => {
                    let name = value();
                    let preset = Preset::ALL
                        .into_iter()
                        .find(|p| format!("{p:?}").eq_ignore_ascii_case(&name))
                        .expect("expected temperate, desert, frozen, volcanic, fungal or lagoon");
                    if arg == "--preset" {
                        let template = preset.world(v.world.seed);
                        v.world.profile = template.profile;
                        v.world.sea_level = template.sea_level;
                    } else {
                        v.world.profile.palette = preset;
                    }
                }
                "--editor" => v.editor = true,
                "--terrain" => {
                    let name = value();
                    v.world.profile.terrain = bevy_planet_engine::Terrain::ALL
                        .into_iter()
                        .find(|p| format!("{p:?}").eq_ignore_ascii_case(&name))
                        .expect(
                            "expected continents, dunes, glaciers, calderas, spires or islands",
                        );
                }
                "--sky" => {
                    let hex = value();
                    let rgb = hex.trim_start_matches('#');
                    assert_eq!(rgb.len(), 6, "expected RRGGBB");
                    v.world.profile.sky = u32::from_str_radix(rgb, 16).expect("expected RRGGBB");
                }
                "--density" | "--clouds" | "--temperature" | "--moisture" | "--relief"
                | "--frequency" | "--roughness" | "--weather-speed" | "--wind" | "--storms"
                | "--haze" | "--time" | "--radius-km" | "--sea-wind" | "--tides" | "--runoff"
                | "--gravity" | "--low-clouds" | "--mid-clouds" | "--high-clouds"
                | "--atmosphere-m" | "--cloud-base" => {
                    let n = value().parse::<f32>().expect("expected a number");
                    assert!(n.is_finite());
                    let p = &mut v.world.profile;
                    match arg.as_str() {
                        "--time" => v.time = n,
                        "--radius-km" => p.physics.radius_m = n.clamp(20., 20000.) * 1000.,
                        "--gravity" => p.physics.gravity_m_s2 = (n > 0.).then_some(n),
                        "--atmosphere-m" => {
                            p.atmosphere_height = bevy_planet_engine::AtmosphereHeight::Explicit {
                                height_m: n.max(0.),
                            }
                        }
                        "--sea-wind" => p.water.wind_m_s = n.clamp(0., 32.),
                        "--tides" => p.water.tides = n.clamp(0., 5.),
                        "--runoff" => p.water.runoff = n.clamp(0., 3.),
                        "--wind" => p.weather.wind = n.clamp(-2., 2.),
                        "--weather-speed" => p.weather.speed = n.clamp(0., 4.),
                        "--storms" => p.weather.storms = n.clamp(0., 2.),
                        "--low-clouds" => p.weather.cloud_layers.x = n.clamp(0., 2.),
                        "--mid-clouds" => p.weather.cloud_layers.y = n.clamp(0., 2.),
                        "--high-clouds" => p.weather.cloud_layers.z = n.clamp(0., 2.),
                        "--cloud-base" => p.weather.cloud_base = n.clamp(18. / 70., 29. / 70.),
                        "--haze" => p.weather.haze = n.clamp(0., 3.),
                        "--density" => p.density = n.clamp(0., 3.),
                        "--clouds" => p.clouds = n.clamp(0., 2.),
                        "--temperature" => p.temperature = n.clamp(-1., 1.),
                        "--moisture" => p.moisture = n.clamp(-1., 1.),
                        "--relief" => p.relief = n.clamp(0.1, 2.),
                        "--frequency" => p.frequency = n.clamp(0.35, 3.5),
                        _ => p.roughness = n.clamp(0., 2.),
                    }
                }
                "--seed" => v.world.seed = value().parse().expect("expected a u32 seed"),
                "--lod" => {
                    v.levels = value()
                        .parse::<u8>()
                        .expect("expected levels 0 to 10")
                        .min(10)
                }
                "--sea" => {
                    v.world.sea_level = value()
                        .parse::<f32>()
                        .ok()
                        .filter(|n| (-0.02..=0.02).contains(n))
                        .expect("sea must be in -0.02..=0.02")
                }
                "--impacts" => {
                    v.world.impacts = value()
                        .parse::<u32>()
                        .ok()
                        .filter(|n| *n <= 10000)
                        .expect("expected 0 to 10000 impacts")
                }
                "--river" => v.water_view = Some(WaterView::River),
                "--falls" => v.water_view = Some(WaterView::Falls),
                "--delta" => v.water_view = Some(WaterView::Delta),
                "--braid" => v.water_view = Some(WaterView::Braid),
                "--lake" => v.water_view = Some(WaterView::Lake),
                "--moon" => v.focus = Focus::Moon,
                "--planet" => v.focus = Focus::Planet,
                "--altitude" => {
                    let height = value()
                        .parse::<f32>()
                        .ok()
                        .filter(|h| (0.009..=8.0).contains(h))
                        .expect("altitude must be in 0.009..=8 radii");
                    v.zoom = height / 2.22;
                    if v.focus == Focus::Pair {
                        v.focus = Focus::Planet;
                    }
                }
                "--yaw" => v.yaw = value().parse::<f32>().expect("yaw in degrees").to_radians(),
                "--tilt" => {
                    v.tilt = value()
                        .parse::<f32>()
                        .expect("tilt in degrees")
                        .clamp(0.0, 85.0)
                        .to_radians()
                }
                "--clear" => v.clouds = false,
                "--still" => v.moving = false,
                "--no-hud" => v.hud = false,
                "--cache-dir" => v.cache_dir = Some(value().into()),
                "--capture" => {
                    v.capture = Some(value());
                    v.moving = false;
                    v.hud = false;
                }
                "--help" => {
                    println!(
                        "Generation: --preset temperate|desert|frozen|volcanic|fungal|lagoon, then --terrain NAME --palette NAME --sky RRGGBB --density N --haze N --clouds N --low-clouds N --mid-clouds N --high-clouds N --cloud-base FRACTION --atmosphere-m METERS --wind N --storms N --weather-speed N --time SECONDS --temperature N --moisture N --relief N --frequency N --roughness N"
                    );
                    println!(
                        "bevy-planet-engine [--seed N] [--sea LEVEL] [--impacts N] [--editor] [--lod 0..10] [--planet|--moon|--river|--lake|--falls|--delta|--braid] [--radius-km N] [--gravity N] [--sea-wind N] [--tides N] [--runoff N] [--altitude RADII] [--yaw DEGREES] [--tilt DEGREES] [--clear] [--still] [--no-hud] [--cache-dir DIRECTORY] [--capture FILE.png]"
                    );
                    std::process::exit(0);
                }
                _ => panic!("unknown option {arg}, use --help"),
            }
        }
        v
    }
    fn moon(&self) -> Vec3 {
        // Inclined circular orbit in the standalone viewer, one lap in four minutes.
        let axis = MOON.cross(Vec3::Z).normalize();
        Quat::from_axis_angle(axis, self.time * std::f32::consts::TAU / 240.) * MOON
    }
    fn ocean(&self, world: World) -> bevy_planet_engine::Ocean {
        let mut sea = world.ocean(self.time);
        sea.add_tide(self.moon(), 0.01);
        sea.add_tide(self.sun_dir() * 300., 250.);
        sea
    }
    fn sun_dir(&self) -> Vec3 {
        Vec3::new(self.sun.sin(), 0.48, self.sun.cos()).normalize()
    }
    fn weather(&self, world: World) -> Vec4 {
        Vec4::new(
            self.time,
            self.clouds as u8 as f32,
            (world.seed % 65536) as f32 * 0.013,
            0.0,
        )
    }
    fn camera(&self, aspect: f32, sampler: Option<&SurfaceSampler>) -> Transform {
        let (center, radius) = match self.focus {
            Focus::Pair => (Vec3::X * 0.46, 1.0),
            Focus::Planet => (Vec3::ZERO, 1.0),
            Focus::Moon => (self.moon(), RADIUS),
        };
        let fit = if self.focus == Focus::Pair {
            (1.55 / aspect).max(1.0)
        } else {
            (1.0 / aspect).max(1.0)
        };
        let offset = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0) * Vec3::Z;
        let height = self.zoom * 2.22;
        let surface = if height < 0.2 {
            sampler.map_or(1.0, |s| s.radius(Dir3::new(offset).unwrap()))
        } else {
            1.0
        };
        let distance = if self.focus == Focus::Pair {
            3.22 * self.zoom * fit
        } else {
            surface + height + (fit - 1.0) * 3.22 * self.zoom.min(1.0)
        };
        let mut camera = Transform::from_translation(center + offset * distance * radius)
            .looking_at(center, Vec3::Y);
        camera.rotate_local_x(self.tilt);
        camera
    }
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Layer {
    Planet,
    Moon,
    Air,
    Sky,
}

fn main() -> AppExit {
    let mut app = App::new();
    let viewer = Viewer::from_args();
    let capture_mode = viewer.capture.is_some();
    app.insert_resource(LodSettings {
        levels: viewer.levels,
        ..default()
    })
    .insert_resource(viewer)
    .add_plugins(
        DefaultPlugins
            .set(bevy::render::RenderPlugin {
                synchronous_pipeline_compilation: capture_mode,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    visible: !capture_mode,
                    title: "Bevy Planet Engine".into(),
                    resolution: (1440, 900).into(),
                    ..default()
                }),
                ..default()
            }),
    );
    // The material plugin starts loading its shader as soon as it is added.
    bevy_planet_engine::material::register_surface_shader(&mut app);
    app.add_plugins((
        MaterialPlugin::<Surface>::default(),
        TerrainLodPlugin,
        RiverPlugin,
    ))
    .add_systems(Startup, (setup, editor::setup))
    .add_systems(
        Update,
        (
            controls,
            editor::update::<Viewer>,
            regenerate,
            animate,
            water_camera,
            orbit_camera,
            update_hud,
            capture,
        )
            .chain(),
    )
    .run()
}

// Cache only startup recipes. Slider edits should never fill the disk.
fn initial_mesh(v: &Viewer) -> Mesh {
    use std::{
        fs::{self, File},
        io::{self, BufWriter, Write},
    };
    let Some(dir) = &v.cache_dir else {
        return v.world.mesh(Body::Planet, SUBDIVISIONS);
    };
    let path = dir.join(v.world.planet_cache_name(SUBDIVISIONS));
    match File::open(&path).and_then(|f| v.world.read_planet(SUBDIVISIONS, f)) {
        Ok(bake) => {
            println!("Loaded planet from {}", path.display());
            return bake.into_parts().1.unwrap();
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => warn!("Rebuilding {} after {e}", path.display()),
    }
    let bake = v.world.bake_planet(SUBDIVISIONS);
    let save = || -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut out = BufWriter::new(File::create_new(&tmp)?);
        let result = bake.write_to(&mut out).and_then(|_| out.flush());
        drop(out);
        let result = result.and_then(|_| fs::rename(&tmp, &path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    };
    if let Err(e) = save() {
        warn!("Could not cache planet at {} ({e})", path.display());
    }
    bake.into_parts().1.unwrap()
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<bevy::render::storage::ShaderBuffer>>,
    v: Res<Viewer>,
) {
    // Use a fixed physical size for reproducible captures even on HiDPI
    // displays, independent of window occlusion and swapchain readback.
    let target = if v.capture.is_some() {
        bevy::camera::RenderTarget::from(images.add(Image::new_target_texture(
            1440,
            900,
            bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb,
            None,
        )))
    } else {
        default()
    };
    commands.spawn((
        target,
        bevy::ui::IsDefaultUiCamera,
        Camera3d::default(),
        v.camera(1.6, None),
        Projection::Perspective(PerspectiveProjection {
            fov: 42.0_f32.to_radians(),
            near: 0.0001,
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Bloom {
            intensity: 0.085,
            ..Bloom::NATURAL
        },
    ));
    let detail = images.add(rock_map());
    let empty = buffers.add(bevy::render::storage::ShaderBuffer::from(vec![Vec4::ZERO]));
    let volume = images.add(bevy_planet_engine::material::cloud_map());
    let planet = initial_mesh(&v);
    let relief = images.add(bevy_planet_engine::material::cloud_relief(&planet));
    commands.insert_resource(Generation {
        relief: relief.clone(),
        displayed: v.world,
        task: None,
    });
    let mut sky = Sphere::new(1.).mesh().ico(8).unwrap();
    sky.invert_winding().unwrap();
    for (layer, center, radius, mesh) in [
        (Layer::Planet, Vec3::ZERO, 1., planet),
        (
            Layer::Moon,
            v.moon(),
            RADIUS,
            v.world.mesh(Body::Moon, SUBDIVISIONS),
        ),
        (
            Layer::Air,
            Vec3::ZERO,
            v.world.atmosphere().outer_radius,
            atmosphere_mesh(),
        ),
        (Layer::Sky, Vec3::ZERO, 200., sky),
    ] {
        let material = surfaces.add(Surface {
            // Atmosphere density uses altitude above the planet's unit radius.
            center_radius: center.extend(if layer == Layer::Air { 1.0 } else { radius }),
            sun_layer: v.sun_dir().extend(layer as u8 as f32),
            weather: v.weather(v.world),
            detail: detail.clone(),
            volume: volume.clone(),
            relief: Some(relief.clone()),
            forecast: v.world.weather(v.time),
            ocean: v.ocean(v.world),
            rivers: empty.clone(),
            treads: empty.clone(),
            planet: Some(v.world),
            inverse_rotation: Vec4::W,
            climate: v.world.profile.into(),
            blend: layer == Layer::Air,
        });
        let base = meshes.add(mesh);
        let mut entity = commands.spawn((
            layer,
            Mesh3d(base.clone()),
            MeshMaterial3d(material),
            Transform::from_translation(center).with_scale(Vec3::splat(radius)),
        ));
        if layer == Layer::Planet {
            entity.insert(Rivers::new(v.world));
        }
        if matches!(layer, Layer::Planet | Layer::Moon) {
            entity.insert(TerrainLod::new(
                base,
                v.world,
                if layer == Layer::Moon {
                    Body::Moon
                } else {
                    Body::Planet
                },
            ));
        }
    }
    for top in [true, false] {
        commands.spawn((
            Hud(top),
            Text::default(),
            TextFont::from_font_size(if top { 17.0 } else { 14.0 }),
            TextColor(Color::srgb(0.76, 0.86, 0.94)),
            Node {
                position_type: PositionType::Absolute,
                left: px(26),
                right: px(26),
                top: if top { px(22) } else { auto() },
                bottom: if top { auto() } else { px(22) },
                ..default()
            },
        ));
    }
}

fn controls(
    mut v: ResMut<Viewer>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    windows: Query<&Window>,
    scroll: Res<AccumulatedMouseScroll>,
    time: Res<Time>,
) {
    use KeyCode::*;
    if v.capture.is_some() {
        return;
    }
    for (key, focus) in [
        (Digit1, Focus::Pair),
        (Digit2, Focus::Planet),
        (Digit3, Focus::Moon),
    ] {
        if keys.just_pressed(key) {
            v.focus = focus;
            v.zoom = 1.1;
            v.yaw = 0.0;
            v.pitch = 0.0;
            v.tilt = 0.0;
        }
    }
    if keys.just_pressed(KeyN) {
        v.world.seed = v.world.seed.wrapping_add(1);
    }
    if keys.just_pressed(KeyP) {
        v.world.seed = v.world.seed.wrapping_sub(1);
    }
    if keys.just_pressed(BracketLeft) {
        v.world.sea_level = (v.world.sea_level - 0.002).max(-0.02);
    }
    if keys.just_pressed(BracketRight) {
        v.world.sea_level = (v.world.sea_level + 0.002).min(0.02);
    }
    if keys.just_pressed(KeyC) {
        v.clouds = !v.clouds;
    }
    if keys.just_pressed(KeyH) {
        v.hud = !v.hud;
    }
    if keys.just_pressed(Space) {
        v.moving = !v.moving;
    }
    v.sun +=
        (keys.pressed(ArrowRight) as i8 - keys.pressed(ArrowLeft) as i8) as f32 * time.delta_secs();
    if v.editor && windows.iter().any(editor::over_panel) {
        return;
    }
    if buttons.pressed(MouseButton::Left) {
        let sensitivity = 0.005 * (v.zoom * 2.5).min(1.0);
        v.yaw -= motion.delta.x * sensitivity;
        v.pitch = (v.pitch - motion.delta.y * sensitivity).clamp(-1.54, 1.54);
    }
    if buttons.pressed(MouseButton::Right) {
        v.tilt = (v.tilt - motion.delta.y * 0.006).clamp(0.0, 85.0_f32.to_radians());
    }
    let units = match scroll.unit {
        MouseScrollUnit::Line => 0.155,
        MouseScrollUnit::Pixel => 0.002,
    };
    v.zoom = (v.zoom * (-scroll.delta.y * units).exp()).clamp(0.009 / 2.22, 8.0 / 2.22);
    if v.focus == Focus::Pair && v.zoom < 0.79 {
        v.focus = Focus::Planet;
    }
}

#[derive(Resource)]
struct Generation {
    relief: Handle<Image>,
    displayed: World,
    task: Option<Task<(World, Mesh, Option<Mesh>)>>,
}

// Keep one build in flight. If several inputs arrive while it runs, skip
// the stale result and build just the most recent selection next.
fn regenerate(
    mut commands: Commands,
    v: Res<Viewer>,
    mut generation: ResMut<Generation>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut layers: Query<(Entity, &Layer, &mut Mesh3d)>,
) {
    if let Some(task) = &mut generation.task {
        let Some((world, planet, moon)) = check_ready(task) else {
            return;
        };
        generation.task = None;
        if v.world.same_surface(&world) && v.world.impacts == world.impacts {
            generation.relief = images.add(bevy_planet_engine::material::cloud_relief(&planet));
            let planet = meshes.add(planet);
            let moon = moon.map(|m| meshes.add(m));
            for (entity, layer, mut handle) in &mut layers {
                let (base, body) = match layer {
                    Layer::Planet => (&planet, Body::Planet),
                    Layer::Moon if moon.is_some() => (moon.as_ref().unwrap(), Body::Moon),
                    _ => continue,
                };
                handle.0 = base.clone();
                if body == Body::Planet {
                    commands.entity(entity).insert(Rivers::new(world));
                }
                commands
                    .entity(entity)
                    .insert(TerrainLod::new(base.clone(), world, body));
            }
            generation.displayed = world;
        }
    }
    let world = v.world;
    if generation.displayed.same_surface(&world) && world.impacts == generation.displayed.impacts {
        generation.displayed = world;
    } else {
        let new_moon = world.seed != generation.displayed.seed
            || world.profile.roughness != generation.displayed.profile.roughness
            || world.impacts != generation.displayed.impacts;
        generation.task = Some(AsyncComputeTaskPool::get().spawn(async move {
            let planet = world.mesh(Body::Planet, SUBDIVISIONS);
            let moon = new_moon.then(|| world.mesh(Body::Moon, SUBDIVISIONS));
            (world, planet, moon)
        }));
    }
}

fn water_camera(
    mut v: ResMut<Viewer>,
    keys: Res<ButtonInput<KeyCode>>,
    rivers: Query<&Rivers>,
    generation: Res<Generation>,
) {
    if keys.just_pressed(KeyCode::KeyR) {
        v.water_view = Some(WaterView::River);
    }
    let Some(view) = v.water_view else { return };
    if generation.task.is_some() {
        return;
    }
    let Some((rivers, net)) = rivers.iter().find_map(|r| Some((r, r.network()?))) else {
        return;
    };
    v.water_view = None;
    let light = v.sun_dir();
    let (point, reach, altitude, label) = match view {
        WaterView::River => {
            let Some(reach) = net
                .reaches()
                .iter()
                .filter(|r| r.start.dot(light) > 0.55 && r.head > 0.0007)
                .max_by(|a, b| a.discharge_m3_s.total_cmp(&b.discharge_m3_s))
            else {
                return;
            };
            ((reach.start + reach.end).normalize(), reach, 0.068, "River")
        }
        WaterView::Braid | WaterView::Delta => {
            let sampler = v.world.sampler(Body::Planet);
            let delta = matches!(view, WaterView::Delta);
            let Some((_, point, reach)) = sampler
                .branches()
                .iter()
                .enumerate()
                .filter(|(_, b)| b.delta == delta)
                .filter_map(|(i, b)| {
                    let mid = sampler.branch_path(i).nth(5)?;
                    let main = sampler.river_path(b.reach).nth(2)?;
                    let p = (*mid.direction + *main.direction).normalize();
                    let separation = sampler
                        .river_path(b.reach)
                        .map(|s| s.direction.distance(*mid.direction))
                        .fold(f32::INFINITY, f32::min);
                    let size = separation * mid.width_m.sqrt();
                    Some(((p.dot(light) > 0.48, (size * 1e6) as usize), p, b.reach))
                })
                .max_by_key(|v| v.0)
            else {
                eprintln!("No matching branch on this planet");
                return;
            };
            (
                point,
                &net.reaches()[reach],
                0.019,
                if delta { "Delta" } else { "Braid" },
            )
        }
        WaterView::Falls => {
            let sampler = v.world.sampler(Body::Planet);
            let mut best = None;
            let mut score = 0.;
            for (i, r) in net.reaches().iter().enumerate() {
                if r.start.dot(light) < 0.45 {
                    continue;
                }
                let mut path = sampler.river_path(i);
                let Some(mut a) = path.next() else {
                    continue;
                };
                for b in path {
                    let drop = a.level - b.level;
                    let weight = drop * a.width_m.min(b.width_m);
                    if drop > 2. * a.direction.distance(*b.direction) && weight > score {
                        score = weight;
                        best = Some(((*a.direction + *b.direction).normalize(), r, 0.008, "Falls"));
                    }
                    a = b;
                }
            }
            let Some(result) = best else {
                eprintln!("No sunlit falls on this planet");
                return;
            };
            result
        }
        WaterView::Lake => {
            let Some(lake) = rivers.lakes().iter().max_by_key(|lake| {
                let span = lake
                    .shoreline()
                    .iter()
                    .map(|p| p.distance(*lake.center))
                    .sum::<f32>();
                (lake.center.dot(light) > 0.68, (span * 1e6) as usize)
            }) else {
                eprintln!("No river-fed lakes on this planet");
                return;
            };
            (*lake.center, &net.reaches()[lake.spillway], 0.022, "Lake")
        }
    };
    v.focus = Focus::Planet;
    v.yaw = point.x.atan2(point.z);
    v.pitch = -point.y.asin();
    if keys.just_pressed(KeyCode::KeyR) {
        v.tilt = 0.;
    }
    // Preserve a closer --altitude when capturing water from the CLI.
    v.zoom = if keys.just_pressed(KeyCode::KeyR) {
        0.068 / 2.22
    } else {
        v.zoom.min(altitude / 2.22)
    };
    println!(
        "{label} at {:.3} degrees yaw, {:.3} degrees pitch, {:.2} m3/s",
        v.yaw.to_degrees(),
        v.pitch.to_degrees(),
        reach.discharge_m3_s
    );
}

fn orbit_camera(
    v: Res<Viewer>,
    generation: Res<Generation>,
    mut cache: Local<Option<(World, Body, SurfaceSampler)>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    window: Single<&Window>,
) {
    let body = if v.focus == Focus::Moon {
        Body::Moon
    } else {
        Body::Planet
    };
    let world = generation.displayed;
    if cache
        .as_ref()
        .is_none_or(|(w, b, _)| *w != world || *b != body)
    {
        *cache = Some((world, body, world.sampler(body)));
    }
    **camera = v.camera(
        window.width() / window.height().max(1.0),
        cache.as_ref().map(|(_, _, s)| s),
    );
}
fn animate(
    generation: Res<Generation>,
    mut v: ResMut<Viewer>,
    time: Res<Time>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut layers: Query<(&Layer, &mut Visibility, &mut Transform)>,
) {
    if v.moving {
        v.time += time.delta_secs();
    }
    // Publish dimensions, weather and water together with their terrain bake.
    let world = generation.displayed;
    for (layer, mut vis, mut transform) in &mut layers {
        if *layer == Layer::Air {
            transform.scale = Vec3::splat(world.atmosphere().outer_radius);
        }
        if *layer == Layer::Moon {
            transform.translation = v.moon();
        }
        *vis = match (v.focus, layer) {
            (Focus::Planet, Layer::Moon) | (Focus::Moon, Layer::Planet | Layer::Air) => {
                Visibility::Hidden
            }
            _ => Visibility::Visible,
        };
    }
    let sea = v.ocean(world);
    for (_, s) in surfaces.iter_mut() {
        s.ocean = sea;
        s.relief = Some(generation.relief.clone());
        s.planet = Some(world);
        if s.sun_layer.w == 1. {
            s.center_radius = v.moon().extend(RADIUS);
        }
        s.sun_layer = v.sun_dir().extend(s.sun_layer.w);
        s.weather = v.weather(world);
        s.forecast = world.weather(v.time);
        s.climate = world.profile.into();
    }
}

#[derive(Component)]
struct Hud(bool);

fn update_hud(
    v: Res<Viewer>,
    generation: Res<Generation>,
    mut hud: Query<(&Hud, &mut Text, &mut Visibility)>,
) {
    for (label, mut text, mut vis) in &mut hud {
        *vis = if v.hud {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if label.0 {
            let name = match v.focus {
                Focus::Pair => "SYSTEM",
                Focus::Planet => "PLANET",
                Focus::Moon => "MOON",
            };
            let status = if v.world == generation.displayed {
                ""
            } else {
                "    /    GENERATING"
            };
            let next = format!(
                "{name}    /    SEED  {:04}    /    SEA  {:+.1}%    /    {} IMPACTS{status}",
                v.world.seed,
                100.0 * v.world.sea_level,
                v.world.impacts
            );
            let next = if v.focus == Focus::Planet {
                let dir = Quat::from_euler(EulerRot::YXZ, v.yaw, v.pitch, 0.) * Vec3::Z;
                let sample = v
                    .ocean(generation.displayed)
                    .sample(Dir3::new(dir).unwrap());
                format!(
                    "{next}    /    TIDE  {:+.2} m    /    WAVE  {:+.2} m",
                    sample.tide_m, sample.wave_m
                )
            } else {
                next
            };
            if text.0 != next {
                text.0 = next;
            }
        } else if text.0.is_empty() {
            text.0="G  Generator    1  System    2  Planet    3  Moon    R  River    Drag  Orbit    Right drag  Tilt    Scroll  Zoom    P / N  Seed    [ / ]  Sea    Arrows  Sun    C  Clouds    Space  Pause    H  Hide".into();
        }
    }
}

fn capture(
    target: Single<&bevy::camera::RenderTarget, With<Camera3d>>,
    mut commands: Commands,
    v: Res<Viewer>,
    mut frames: Local<u32>,
    lod: Query<&TerrainLod>,
    rivers: Query<&Rivers>,
) {
    if let Some(path) = &v.capture {
        if lod.iter().any(TerrainLod::pending) || rivers.iter().any(Rivers::pending) {
            *frames = 0;
            return;
        }
        *frames += 1;
        if *frames == 90 {
            println!(
                "Refined vertices: {}",
                lod.iter().map(|l| l.extra_vertices).sum::<usize>()
            );
            let path = path.clone();
            commands
                .spawn(Screenshot::image(target.as_image().unwrap().clone()))
                .observe(
                    move |frame: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        let result = frame
                            .image
                            .clone()
                            .try_into_dynamic()
                            .map_err(|err| err.to_string())
                            .and_then(|img| {
                                let rgb = img.into_rgb8();
                                // A failed shader can leave only the clear color and tone-map dither.
                                let (lo, hi) = rgb
                                    .as_raw()
                                    .iter()
                                    .fold((255u8, 0u8), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                                if hi - lo < 16 {
                                    return Err("blank frame, check shader startup".to_string());
                                }
                                rgb.save(&path).map_err(|err| err.to_string())
                            });
                        exit.write(match result {
                            Ok(()) => AppExit::Success,
                            Err(err) => {
                                error!("Cannot save {path}: {err}");
                                AppExit::error()
                            }
                        });
                    },
                );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_zoom_is_relative_to_each_body() {
        for (focus, body, center, radius) in [
            (Focus::Planet, Body::Planet, Vec3::ZERO, 1.0),
            (Focus::Moon, Body::Moon, MOON, RADIUS),
        ] {
            let mut v = Viewer {
                focus,
                zoom: 0.009 / 2.22,
                ..default()
            };
            let sampler = v.world.sampler(body);
            for i in 0..48 {
                v.yaw = i as f32 * 0.25;
                let pos = (v.camera(1.6, Some(&sampler)).translation - center) / radius;
                let clearance = pos.length() - sampler.radius(Dir3::new(pos).unwrap());
                assert!((clearance - 0.009).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn keyboard_can_switch_focus_and_recover_the_seed() {
        let mut app = App::new();
        app.insert_resource(Viewer::default())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<AccumulatedMouseMotion>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<Time>()
            .add_systems(Update, controls);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in [
            KeyCode::Digit3,
            KeyCode::KeyN,
            KeyCode::KeyC,
            KeyCode::Space,
            KeyCode::BracketRight,
        ] {
            keys.press(key);
        }
        app.update();
        let v = app.world().resource::<Viewer>();
        assert_eq!(v.focus, Focus::Moon);
        assert_eq!(v.world.seed, 43);
        assert!(!v.clouds && !v.moving);
        assert!((v.world.sea_level - 0.004).abs() < 1e-6);
        assert!(v.camera(1.6, None).translation.distance(MOON) > RADIUS);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        for key in [KeyCode::Digit1, KeyCode::KeyP, KeyCode::BracketLeft] {
            keys.press(key);
        }
        app.update();
        let v = app.world().resource::<Viewer>();
        assert_eq!(v.focus, Focus::Pair);
        assert_eq!(v.world, World::default());
    }

    #[test]
    fn shell_and_materials_follow_the_displayed_generation() {
        let mut app = App::new();
        let displayed = World::default();
        let mut pending = displayed;
        pending.profile.physics.radius_m = 6_371_000.;
        app.init_resource::<Time>()
            .init_resource::<Assets<Surface>>()
            .insert_resource(Viewer {
                world: pending,
                moving: false,
                ..default()
            })
            .insert_resource(Generation {
                displayed,
                relief: default(),
                task: None,
            })
            .add_systems(Update, animate);
        let air = app
            .world_mut()
            .spawn((Layer::Air, Transform::default(), Visibility::Visible))
            .id();
        let material = app
            .world_mut()
            .resource_mut::<Assets<Surface>>()
            .add(Surface {
                center_radius: Vec4::W,
                sun_layer: Vec4::ZERO,
                weather: default(),
                detail: default(),
                volume: default(),
                relief: None,
                forecast: default(),
                ocean: default(),
                rivers: default(),
                treads: default(),
                planet: None,
                inverse_rotation: Vec4::W,
                climate: displayed.profile.into(),
                blend: true,
            });
        for world in [displayed, pending] {
            app.world_mut().resource_mut::<Generation>().displayed = world;
            app.update();
            let surface = app
                .world()
                .resource::<Assets<Surface>>()
                .get(&material)
                .unwrap();
            let time = app.world().resource::<Viewer>().time;
            assert_eq!(surface.forecast, world.weather(time));
            assert_eq!(surface.ocean.scale.x, world.profile.physics.radius());
            assert_eq!(
                app.world().get::<Transform>(air).unwrap().scale,
                Vec3::splat(world.atmosphere().outer_radius)
            );
        }
    }

    #[test]
    fn regeneration_skips_stale_seeds_and_preserves_moon_on_sea_change() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Viewer>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .insert_resource(Generation {
                relief: default(),
                displayed: World::default(),
                task: None,
            })
            .add_systems(Update, regenerate);
        let planet = app
            .world_mut()
            .spawn((Layer::Planet, Mesh3d::default()))
            .id();
        let moon = app.world_mut().spawn((Layer::Moon, Mesh3d::default())).id();
        app.world_mut().resource_mut::<Viewer>().world.seed = 70;
        app.update();
        app.world_mut().resource_mut::<Viewer>().world.seed = 71;
        let wait = |app: &mut App| {
            let start = std::time::Instant::now();
            loop {
                app.update();
                let generated = app.world().resource::<Generation>();
                assert_ne!(generated.displayed.seed, 70);
                if generated.displayed == app.world().resource::<Viewer>().world {
                    break;
                }
                assert!(start.elapsed().as_secs() < 60, "generation timed out");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(&mut app);
        let mesh_id = |app: &App, id| app.world().get::<Mesh3d>(id).unwrap().0.id();
        let (land, rock) = (mesh_id(&app, planet), mesh_id(&app, moon));
        assert_ne!(land, rock);
        app.world_mut().resource_mut::<Viewer>().world.sea_level = 0.01;
        wait(&mut app);
        assert_ne!(land, mesh_id(&app, planet));
        assert_eq!(rock, mesh_id(&app, moon));
    }
}
