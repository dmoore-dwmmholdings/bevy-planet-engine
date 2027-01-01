use bevy::{
    core_pipeline::tonemapping::Tonemapping,
    post_process::bloom::Bloom,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use bevy_planet_engine::{PlanetPlugin, SkySettings, Starfield};

#[derive(Resource, Default)]
pub struct Playback {
    pub time: f32,
    pub capture: Option<String>,
    pub queue: std::collections::VecDeque<(f32, String)>,
    pub paused: bool,
    pub editor: bool,
}

pub fn demo(title: &str, mut option: impl FnMut(&str) -> bool) -> App {
    let mut args = std::env::args().skip(1);
    let mut playback = Playback::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--editor" => playback.editor = true,
            "--time" => playback.time = args.next().unwrap().parse().unwrap(),
            "--capture" => playback.capture = Some(args.next().expect("PNG path")),
            _ if option(&arg) => (),
            _ => panic!("Unknown demo option {arg}"),
        }
    }
    playback.paused = playback.capture.is_some();
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(bevy::render::RenderPlugin {
                // Do not capture the panels while the volume shader is still compiling.
                synchronous_pipeline_compilation: playback.capture.is_some()
                    || std::env::var_os("BPE_TOUR_BENCH").is_some()
                    || std::env::var_os("BPE_CONVOY_BENCH").is_some(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: title.into(),
                    resolution: (1440, 900).into(),
                    ..default()
                }),
                ..default()
            }),
        PlanetPlugin,
    ))
    .insert_resource(playback)
    .add_systems(Startup, setup)
    .add_systems(PreUpdate, tick)
    .add_systems(Update, capture);
    app
}

fn setup(mut commands: Commands) {
    commands.spawn(Starfield);
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 0.0002,
            fov: 42f32.to_radians(),
            ..default()
        }),
        Tonemapping::TonyMcMapface,
        Bloom {
            intensity: 0.13,
            ..Bloom::NATURAL
        },
    ));
}

pub fn tick(
    mut playback: ResMut<Playback>,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut sky: ResMut<SkySettings>,
) {
    if keys.just_pressed(KeyCode::Space) {
        playback.paused = !playback.paused;
    }
    if !playback.paused {
        playback.time += time.delta_secs();
    }
    sky.seconds = playback.time;
    sky.animate = false;
}
fn capture(
    target: Single<&bevy::camera::RenderTarget, With<Camera3d>>,
    mut commands: Commands,
    mut playback: ResMut<Playback>,
    mut frame: Local<u32>,
    lod: Query<&bevy_planet_engine::TerrainLod>,
    rivers: Query<&bevy_planet_engine::Rivers>,
) {
    if playback.capture.is_none() {
        return;
    }
    if lod.iter().any(|l| l.pending()) || rivers.iter().any(|r| r.pending()) {
        *frame = 0;
        return;
    }
    *frame += 1;
    // With synchronous compilation and all mesh jobs settled, wait for
    // the render world to catch up before advancing the capture queue.
    if *frame == 16 {
        *frame = 0;
        let path = playback.capture.take().unwrap();
        commands.spawn(Screenshot((*target).clone())).observe(
            move |shot: On<ScreenshotCaptured>,
                  mut exit: MessageWriter<AppExit>,
                  mut playback: ResMut<Playback>| {
                let img = shot.image.clone().try_into_dynamic().unwrap().into_rgb8();
                // Exclude the control panels from the render smoke test.
                let (lo, hi) = img
                    .enumerate_pixels()
                    .filter(|(x, _, _)| *x >= img.width() / 3 && *x < 2 * img.width() / 3)
                    .map(|(_, _, rgb)| rgb.0[1])
                    .fold((255u8, 0u8), |(lo, hi), g| (lo.min(g), hi.max(g)));
                assert!(hi - lo >= 12, "Empty scene, check shader startup");
                img.save(&path).unwrap();
                if let Some((time, next)) = playback.queue.pop_front() {
                    playback.capture = Some(next);
                    playback.time = time;
                } else {
                    exit.write(AppExit::Success);
                }
            },
        );
    }
}
