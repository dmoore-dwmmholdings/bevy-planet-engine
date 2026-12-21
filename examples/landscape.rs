//! cargo run --example landscape
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use bevy_planet_engine::{Landscape2d, Landscape2dPlugin, Preset};

#[derive(Resource)]
struct Demo {
    preset: usize,
    seed: u32,
    x: f32,
    day: f32,
    capture: Option<String>,
    guide: bool,
}

fn main() -> AppExit {
    let mut demo = Demo {
        preset: 0,
        seed: 42,
        x: 0.,
        day: 0.32,
        capture: None,
        guide: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut next = || args.next().expect("missing value");
        match arg.as_str() {
            "--capture" => demo.capture = Some(next()),
            "--preset" => {
                demo.preset = match next().as_str() {
                    "temperate" => 0,
                    "desert" => 1,
                    "frozen" => 2,
                    "volcanic" => 3,
                    "fungal" => 4,
                    "lagoon" => 5,
                    _ => panic!("expected temperate, desert, frozen, volcanic, fungal or lagoon"),
                }
            }
            "--x" => demo.x = next().parse().unwrap(),
            "--day" => demo.day = next().parse().unwrap(),
            "--seed" => demo.seed = next().parse().unwrap(),
            "--guide" => demo.guide = true,
            _ => panic!("unknown argument {arg}"),
        }
    }
    App::new().add_plugins((
        DefaultPlugins.set(WindowPlugin{
            primary_window:Some(Window{
                title:"Bevy Planet Engine  /  Landscapes     A D pan   W S rise   +/- zoom   1–6 preset   R seed   T time   Space pause   G ground".into(),
                resolution:(1440,900).into(),..default()
            }),..default()
        }).set(bevy::render::RenderPlugin{
            synchronous_pipeline_compilation:demo.capture.is_some(),..default()
        }),Landscape2dPlugin))
        .insert_resource(demo)
        .add_systems(Startup,stage)
        .add_systems(Update,(controls,capture))
        .run()
}

#[derive(Component)]
struct Marker;

fn stage(mut commands: Commands, demo: Res<Demo>) {
    let mut landscape = Landscape2d::new(Preset::ALL[demo.preset].world(demo.seed));
    landscape.day = demo.day;
    landscape.animate = demo.capture.is_none();
    commands.spawn((Camera2d, landscape, Transform::from_xyz(demo.x, 150., 0.)));
    // A game sprite placed using the very same surface as the shader.
    commands.spawn((
        Marker,
        Sprite::from_color(Color::srgb(1., 0.37, 0.055), Vec2::new(14., 24.)),
        Visibility::Hidden,
    ));
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut demo: ResMut<Demo>,
    camera: Single<(&mut Transform, &mut Projection, &mut Landscape2d), Without<Marker>>,
    marker: Single<(&mut Transform, &mut Visibility), With<Marker>>,
) {
    let (mut t, mut projection, mut l) = camera.into_inner();
    let Projection::Orthographic(ortho) = &mut *projection else {
        return;
    };
    let axis = |a, b| f32::from(keys.pressed(a)) - f32::from(keys.pressed(b));
    let dt = time.delta_secs();
    let zoom = axis(KeyCode::Minus, KeyCode::Equal);
    ortho.scale = (ortho.scale * (dt * zoom).exp()).clamp(0.25, 3.);
    t.translation.x += dt * ortho.scale * 420. * axis(KeyCode::KeyD, KeyCode::KeyA);
    t.translation.y += dt * ortho.scale * 320. * axis(KeyCode::KeyW, KeyCode::KeyS);
    if keys.just_pressed(KeyCode::Space) {
        l.animate = !l.animate;
    }
    if keys.just_pressed(KeyCode::KeyT) {
        l.day = (l.day + 0.125).fract();
    }
    if keys.just_pressed(KeyCode::KeyG) {
        demo.guide = !demo.guide;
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
    if demo.is_changed() {
        l.world = Preset::ALL[demo.preset].world(demo.seed);
    }
    let (mut actor, mut visibility) = marker.into_inner();
    *visibility = if demo.guide {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let x = t.translation.x;
    actor.translation = Vec3::new(x, l.sample(x).height + 12., 0.);
}

fn capture(mut commands: Commands, demo: Res<Demo>, mut frame: Local<u32>) {
    let Some(path) = &demo.capture else {
        return;
    };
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
