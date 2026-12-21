mod material;

use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    post_process::bloom::Bloom,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use bevy_planet_engine::{Body, World};
use material::{Surface, rock_map};

const MOON: Vec3 = Vec3::new(1.86, 0.46, -0.47);
const RADIUS: f32 = 0.355;
const SUBDIVISIONS: u16 = 190;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Focus {
    Pair,
    Planet,
    Moon,
}

#[derive(Resource)]
struct Viewer {
    world: World,
    focus: Focus,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    sun: f32,
    time: f32,
    clouds: bool,
    moving: bool,
    hud: bool,
    capture: Option<String>,
}
impl Viewer {
    fn from_args() -> Self {
        let mut v = Self {
            world: World::default(),
            focus: Focus::Pair,
            yaw: 0.0,
            pitch: 0.0,
            zoom: 1.0,
            sun: -0.95,
            time: 0.0,
            clouds: true,
            moving: true,
            hud: true,
            capture: None,
        };
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .unwrap_or_else(|| panic!("missing value for {arg}"))
            };
            match arg.as_str() {
                "--seed" => v.world.seed = value().parse().expect("expected a u32 seed"),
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
                "--moon" => v.focus = Focus::Moon,
                "--planet" => v.focus = Focus::Planet,
                "--clear" => v.clouds = false,
                "--still" => v.moving = false,
                "--no-hud" => v.hud = false,
                "--capture" => {
                    v.capture = Some(value());
                    v.moving = false;
                    v.hud = false;
                }
                "--help" => {
                    println!(
                        "bevy-planet-engine [--seed N] [--sea LEVEL] [--impacts N] [--planet|--moon] [--clear] [--still] [--no-hud] [--capture FILE.png]"
                    );
                    std::process::exit(0);
                }
                _ => panic!("unknown option {arg}, use --help"),
            }
        }
        v
    }
    fn sun_dir(&self) -> Vec3 {
        Vec3::new(self.sun.sin(), 0.48, self.sun.cos()).normalize()
    }
    fn weather(&self) -> Vec4 {
        Vec4::new(
            self.time,
            self.clouds as u8 as f32,
            (self.world.seed % 65536) as f32 * 0.013,
            0.0,
        )
    }
    fn camera(&self, aspect: f32) -> Transform {
        let (center, radius) = match self.focus {
            Focus::Pair => (Vec3::X * 0.46, 1.0),
            Focus::Planet => (Vec3::ZERO, 1.0),
            Focus::Moon => (MOON, RADIUS),
        };
        let fit = if self.focus == Focus::Pair {
            (1.55 / aspect).max(1.0)
        } else {
            (1.0 / aspect).max(1.0)
        };
        let offset = Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0) * Vec3::Z;
        Transform::from_translation(center + offset * 3.22 * radius * self.zoom * fit)
            .looking_at(center, Vec3::Y)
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
    app.insert_resource(Viewer::from_args())
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Bevy Planet Engine".into(),
                resolution: (1440, 900).into(),
                ..default()
            }),
            ..default()
        }));
    // The material plugin starts loading its shader as soon as it is added.
    bevy::asset::embedded_asset!(&mut app, "surface.wesl");
    app.add_plugins(MaterialPlugin::<Surface>::default())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (controls, regenerate, animate, update_hud, capture).chain(),
        )
        .run()
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut images: ResMut<Assets<Image>>,
    v: Res<Viewer>,
) {
    commands.spawn((
        Camera3d::default(),
        v.camera(1.6),
        Projection::Perspective(PerspectiveProjection {
            fov: 42.0_f32.to_radians(),
            near: 0.004,
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Bloom {
            intensity: 0.085,
            ..Bloom::NATURAL
        },
    ));
    let detail = images.add(rock_map());
    commands.insert_resource(Generation {
        displayed: v.world,
        task: None,
    });
    for layer in [Layer::Planet, Layer::Moon, Layer::Air, Layer::Sky] {
        let (center, radius, mesh) = match layer {
            Layer::Planet => (Vec3::ZERO, 1.0, v.world.mesh(Body::Planet, SUBDIVISIONS)),
            Layer::Moon => (MOON, RADIUS, v.world.mesh(Body::Moon, SUBDIVISIONS)),
            Layer::Air => (Vec3::ZERO, 1.07, Sphere::new(1.0).mesh().ico(54).unwrap()),
            Layer::Sky => {
                let mut sphere = Sphere::new(1.0).mesh().ico(8).unwrap();
                sphere.invert_winding().unwrap();
                (Vec3::ZERO, 200.0, sphere)
            }
        };
        let material = surfaces.add(Surface {
            center_radius: center.extend(radius),
            sun_layer: v.sun_dir().extend(layer as u8 as f32),
            weather: v.weather(),
            detail: detail.clone(),
            blend: layer == Layer::Air,
        });
        commands.spawn((
            layer,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::from_translation(center).with_scale(Vec3::splat(radius)),
        ));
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
            v.zoom = 1.0;
            v.yaw = 0.0;
            v.pitch = 0.0;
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
    if buttons.pressed(MouseButton::Left) {
        v.yaw -= motion.delta.x * 0.005;
        v.pitch = (v.pitch - motion.delta.y * 0.005).clamp(-1.54, 1.54);
    }
    let units = match scroll.unit {
        MouseScrollUnit::Line => 0.085,
        MouseScrollUnit::Pixel => 0.001,
    };
    let min_zoom = if v.focus == Focus::Pair { 0.78 } else { 0.34 };
    v.zoom = (v.zoom * (-scroll.delta.y * units).exp()).clamp(min_zoom, 3.0);
}

#[derive(Resource)]
struct Generation {
    displayed: World,
    task: Option<Task<(World, Mesh, Option<Mesh>)>>,
}

// Keep one build in flight. If several inputs arrive while it runs, skip
// the stale result and build just the most recent selection next.
fn regenerate(
    v: Res<Viewer>,
    mut generation: ResMut<Generation>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut layers: Query<(&Layer, &mut Mesh3d)>,
) {
    if let Some(task) = &mut generation.task {
        let Some((world, planet, moon)) = check_ready(task) else {
            return;
        };
        generation.task = None;
        if v.world == world {
            let planet = meshes.add(planet);
            let moon = moon.map(|m| meshes.add(m));
            for (layer, mut handle) in &mut layers {
                match layer {
                    Layer::Planet => handle.0 = planet.clone(),
                    Layer::Moon => {
                        if let Some(new) = &moon {
                            handle.0 = new.clone();
                        }
                    }
                    _ => {}
                }
            }
            generation.displayed = world;
        }
    }
    let world = v.world;
    if generation.displayed != world {
        let new_moon = world.seed != generation.displayed.seed;
        generation.task = Some(AsyncComputeTaskPool::get().spawn(async move {
            let planet = world.mesh(Body::Planet, SUBDIVISIONS);
            let moon = new_moon.then(|| world.mesh(Body::Moon, SUBDIVISIONS));
            (world, planet, moon)
        }));
    }
}

fn animate(
    mut v: ResMut<Viewer>,
    time: Res<Time>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    window: Single<&Window>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut layers: Query<(&Layer, &mut Visibility)>,
) {
    if v.moving {
        v.time += time.delta_secs();
    }
    **camera = v.camera(window.width() / window.height().max(1.0));
    for (layer, mut vis) in &mut layers {
        *vis = match (v.focus, layer) {
            (Focus::Planet, Layer::Moon) | (Focus::Moon, Layer::Planet | Layer::Air) => {
                Visibility::Hidden
            }
            _ => Visibility::Visible,
        };
    }
    for (_, s) in surfaces.iter_mut() {
        s.sun_layer = v.sun_dir().extend(s.sun_layer.w);
        s.weather = v.weather();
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
            if text.0 != next {
                text.0 = next;
            }
        } else if text.0.is_empty() {
            text.0="1  System     2  Planet     3  Moon       Drag  Orbit     Scroll  Zoom       P / N  Seed     [ / ]  Sea     Arrows  Sun     C  Clouds     Space  Pause     H  Hide".into();
        }
    }
}

fn capture(mut commands: Commands, v: Res<Viewer>, mut frames: Local<u32>) {
    if let Some(path) = &v.capture {
        *frames += 1;
        if *frames == 90 {
            let path = path.clone();
            commands.spawn(Screenshot::primary_window()).observe(
                move |frame: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                    let result = frame
                        .image
                        .clone()
                        .try_into_dynamic()
                        .map_err(|err| err.to_string())
                        .and_then(|img| img.into_rgb8().save(&path).map_err(|err| err.to_string()));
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
