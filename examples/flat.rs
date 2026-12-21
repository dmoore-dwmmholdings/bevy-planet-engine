//! A game-owned camera, input and ground constraint using the flat terrain plugin.
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use bevy_planet_engine::{FlatPending, FlatTerrainPlugin, FlatWorld, Preset};

#[derive(Resource)]
struct Demo {
    preset: usize,
    seed: u32,
    start: Vec3,
    yaw: f32,
    pitch: f32,
    walk: bool,
    sky_only: bool,
    seconds: f32,
    capture: Option<String>,
}

fn main() -> AppExit {
    let mut demo = Demo {
        preset: 0,
        seed: 42,
        start: Vec3::new(0., 85., 160.),
        yaw: 0.,
        pitch: -16.,
        walk: false,
        sky_only: false,
        seconds: 0.,
        capture: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        let mut value = || args.next().expect("expected a value");
        match key.as_str() {
            "--preset" => {
                demo.preset = match value().as_str() {
                    "temperate" => 0,
                    "desert" => 1,
                    "frozen" => 2,
                    "volcanic" => 3,
                    "fungal" => 4,
                    "lagoon" => 5,
                    _ => panic!("unknown preset"),
                }
            }
            "--seed" => demo.seed = value().parse().unwrap(),
            "--x" => demo.start.x = value().parse().unwrap(),
            "--z" => demo.start.z = value().parse().unwrap(),
            "--height" => demo.start.y = value().parse().unwrap(),
            "--yaw" => demo.yaw = value().parse().unwrap(),
            "--pitch" => demo.pitch = value().parse().unwrap(),
            "--time" => demo.seconds = value().parse().unwrap(),
            "--walk" => demo.walk = true,
            "--sky-only" => demo.sky_only = true,
            "--capture" => demo.capture = Some(value()),
            _ => panic!("unknown option {key}"),
        }
    }
    App::new().add_plugins((
        DefaultPlugins.set(WindowPlugin{
            primary_window:Some(Window{title:"Bevy Planet Engine  /  Flat world     WASD move   arrows look   Q E down/up   F walk   1–6 worlds   R seed   Space pause".into(),
                resolution:(1440,900).into(),..default()}),..default()
        }).set(bevy::render::RenderPlugin{synchronous_pipeline_compilation:demo.capture.is_some(),..default()}),
        FlatTerrainPlugin))
        .insert_resource(demo)
        .add_systems(Startup,setup)
        .add_systems(Update,(controls,capture))
        .run()
}
fn setup(mut commands: Commands, demo: Res<Demo>) {
    let mut scene = FlatWorld::new(Preset::ALL[demo.preset].world(demo.seed));
    if demo.sky_only {
        scene.radius = 0;
    }
    scene.seconds = demo.seconds;
    scene.animate = demo.capture.is_none();
    commands.spawn((
        Camera3d::default(),
        scene,
        Transform::from_translation(demo.start),
        Projection::Perspective(PerspectiveProjection {
            far: 3000.,
            near: 0.07,
            fov: 60f32.to_radians(),
            ..default()
        }),
    ));
}
fn controls(
    mut demo: ResMut<Demo>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    camera: Single<(&mut Transform, &mut FlatWorld)>,
) {
    let (mut t, mut scene) = camera.into_inner();
    let dt = time.delta_secs();
    let axis = |a, b| f32::from(keys.pressed(a)) - f32::from(keys.pressed(b));
    if keys.just_pressed(KeyCode::KeyF) {
        demo.walk = !demo.walk;
    }
    if keys.just_pressed(KeyCode::Space) {
        scene.animate = !scene.animate;
    }
    if keys.just_pressed(KeyCode::KeyR) {
        demo.seed = demo.seed.wrapping_add(1);
    }
    for (i, key) in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
    ]
    .into_iter()
    .enumerate()
    {
        if keys.just_pressed(key) {
            demo.preset = i;
        }
    }
    scene.terrain.world = Preset::ALL[demo.preset].world(demo.seed);
    demo.yaw += dt * 68. * axis(KeyCode::ArrowLeft, KeyCode::ArrowRight);
    demo.pitch += dt * 56. * axis(KeyCode::ArrowUp, KeyCode::ArrowDown);
    if buttons.pressed(MouseButton::Right) {
        demo.yaw -= motion.delta.x * 0.16;
        demo.pitch -= motion.delta.y * 0.16;
    }
    demo.pitch = demo.pitch.clamp(-87., 87.);
    let yaw = Quat::from_rotation_y(demo.yaw.to_radians());
    t.rotation = yaw * Quat::from_rotation_x(demo.pitch.to_radians());
    let speed = if demo.walk { 6. } else { 58. }
        * if keys.pressed(KeyCode::ShiftLeft) {
            3.
        } else {
            1.
        };
    t.translation += yaw
        * Vec3::new(
            axis(KeyCode::KeyD, KeyCode::KeyA),
            axis(KeyCode::KeyE, KeyCode::KeyQ),
            axis(KeyCode::KeyS, KeyCode::KeyW),
        )
        .normalize_or_zero()
        * speed
        * dt;
    let floor = scene.terrain.sample(t.translation.xz()).height.max(0.) + 1.8;
    if !demo.sky_only && (demo.walk || t.translation.y < floor) {
        t.translation.y = floor;
    }
}
fn capture(
    mut commands: Commands,
    demo: Res<Demo>,
    pending: Query<&FlatPending>,
    mut frame: Local<u32>,
) {
    let Some(path) = &demo.capture else {
        return;
    };
    if !pending.iter().any(|p| p.0 == 0) {
        *frame = 0;
        return;
    }
    *frame += 1;
    if *frame == 24 {
        let path = path.clone();
        commands.spawn(Screenshot::primary_window()).observe(
            move |shot: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                let img = shot.image.clone().try_into_dynamic().unwrap().into_rgb8();
                let (lo, hi) = img
                    .pixels()
                    .map(|rgb| rgb.0[1])
                    .fold((255, 0), |(lo, hi), g| (lo.min(g), hi.max(g)));
                assert!(hi - lo > 12, "Blank frame, check the shader");
                img.save(&path).unwrap();
                exit.write(AppExit::Success);
            },
        );
    }
}
