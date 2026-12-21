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
    pub paused: bool,
    pub editor: bool,
}

pub fn demo(title: &str) -> App {
    let mut playback = Playback::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--editor" => playback.editor = true,
            "--time" => playback.time = args.next().unwrap().parse().unwrap(),
            "--capture" => playback.capture = Some(args.next().expect("PNG path")),
            _ => panic!("Expected --time SECONDS or --capture PATH.png"),
        }
    }
    playback.paused = playback.capture.is_some();
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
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

fn tick(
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
    mut commands: Commands,
    playback: Res<Playback>,
    mut frame: Local<u32>,
    lod: Query<&bevy_planet_engine::TerrainLod>,
) {
    let Some(path) = &playback.capture else {
        return;
    };
    if lod.iter().any(|l| l.pending()) {
        *frame = 0;
        return;
    }
    *frame += 1;
    if *frame == 90 {
        let path = path.clone();
        commands.spawn(Screenshot::primary_window()).observe(
            move |shot: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                let img = shot.image.clone().try_into_dynamic().unwrap().into_rgb8();
                assert!(img.as_raw().iter().any(|v| *v > 110), "Empty frame");
                img.save(&path).unwrap();
                exit.write(AppExit::Success);
            },
        );
    }
}
