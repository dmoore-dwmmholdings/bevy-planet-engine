//! Fixed-seed, 1440x900 frame intervals during a round trip from orbit.
//! cargo run --example planet_benchmark -- [--multi] [--clouds | --fast-clouds] [--contacts] [--tiles] [--repeat]
//! --deformation replaces the sweep with matched desert runs without and with damage.
//! --depth-prepass and --normal-prepass exercise the surface displacement pipelines.
//! Includes renderer pacing. Use the same machine and build for comparisons.
use bevy::{camera::RenderTarget, prelude::*, render::render_resource::TextureFormat};
use bevy_planet_engine::{
    Body, BodyKind, CelestialBody, CloudQuality, Deformation, Impact, PlanetPlugin, Preset, Rivers,
    SkySettings, TerrainLod, World,
};
use std::time::Instant;

fn main() -> AppExit {
    let mut app = App::new();
    let fast = std::env::args().any(|arg| arg == "--fast-clouds");
    if fast {
        app.insert_resource(CloudQuality::Fast);
    }
    if std::env::args().any(|arg| arg == "--tiles") {
        app.insert_resource(bevy_planet_engine::TiledWater);
    }
    app.add_plugins((
        // The only target is an image. A hidden window can deadlock
        // renderer shutdown on macOS when winit waits for its main thread.
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>(),
        bevy::app::ScheduleRunnerPlugin::run_loop(std::time::Duration::ZERO),
        PlanetPlugin,
    ))
    .insert_resource(SkySettings {
        clouds: fast || std::env::args().any(|arg| arg == "--clouds"),
        animate: false,
        ..default()
    })
    .init_resource::<Uploads>()
    .add_systems(PreUpdate, count_uploads)
    .add_systems(Startup, setup)
    .add_systems(Update, (enable_contacts, sweep).chain())
    .run()
}
fn enable_contacts(mut bodies: Query<&mut TerrainLod, Added<TerrainLod>>) {
    if !bodies.is_empty() && std::env::args().any(|arg| arg == "--contacts") {
        for mut lod in &mut bodies {
            lod.enable_ground_contacts();
        }
    }
}
fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let compare = std::env::args().any(|a| a == "--deformation");
    let count = if std::env::args().any(|a| a == "--multi") {
        3
    } else {
        1
    };
    for i in 0..count {
        let seed = 42 + i;
        let world = if compare {
            let mut w = Preset::Desert.world(seed);
            w.profile.water.runoff = 0.;
            w.sea_level = -0.014;
            w
        } else {
            World { seed, ..default() }
        };
        let bake = world.bake_planet(190);
        let mut body = commands.spawn((
            CelestialBody::new(BodyKind::Planet(world), 1., 1.).with_resolution(190),
            bake,
            Transform::from_xyz([0., 2.5, -2.5][i as usize], 0., 0.),
        ));
        if compare && i == 0 {
            body.insert(Deformation::default());
            let height = world.sampler(Body::Planet).radius(Dir3::Z);
            commands.insert_resource(CloseView(
                Transform::from_xyz(0., -0.004, height + 0.006)
                    .looking_at(Vec3::Z * height, Vec3::Z),
            ));
        }
    }
    let target = images.add(Image::new_target_texture(
        1440,
        900,
        TextureFormat::Bgra8UnormSrgb,
        None,
    ));
    let mut camera = commands.spawn((
        Camera3d::default(),
        RenderTarget::from(target),
        Transform::from_xyz(0., 0., 7.),
        Projection::Perspective(PerspectiveProjection {
            near: 0.0001,
            ..default()
        }),
    ));
    if std::env::args().any(|a| a == "--depth-prepass") {
        camera.insert(bevy::core_pipeline::prepass::DepthPrepass);
    }
    if std::env::args().any(|a| a == "--normal-prepass") {
        camera.insert(bevy::core_pipeline::prepass::NormalPrepass);
    }
}
// Source payload only. Driver alignment and staging buffers are excluded.
#[derive(Default, Resource)]
struct Uploads {
    count: usize,
    bytes: usize,
    peak: usize,
}
fn count_uploads(
    mut events: MessageReader<AssetEvent<Mesh>>,
    meshes: Res<Assets<Mesh>>,
    mut totals: ResMut<Uploads>,
) {
    let mut bytes = 0;
    for event in events.read() {
        if let AssetEvent::Added { id } = event
            && let Some(mesh) = meshes.get(*id)
            && mesh
                .asset_usage
                .contains(bevy::asset::RenderAssetUsages::MAIN_WORLD)
        {
            bytes += mesh
                .attributes()
                .map(|(_, v)| v.get_bytes().len())
                .sum::<usize>();
            bytes += match mesh.indices() {
                Some(bevy::mesh::Indices::U32(i)) => 4 * i.len(),
                Some(bevy::mesh::Indices::U16(i)) => 2 * i.len(),
                None => 0,
            };
            totals.count += 1;
        }
    }
    totals.bytes += bytes;
    totals.peak = totals.peak.max(bytes);
}
#[derive(Default)]
struct Run {
    pass: usize,
    warm: u32,
    start: Option<Instant>,
    ms: Vec<f64>,
    peak: usize,
    swaps: usize,
    previous: usize,
}
#[derive(Resource)]
struct CloseView(Transform);

fn damage(layer: &mut Deformation) {
    let dir = |x, y| Dir3::new(Vec3::new(x, y, 1.)).unwrap();
    for i in 0..16 {
        let center = dir(
            (i % 4) as f32 * 0.002 - 0.003,
            (i / 4) as f32 * 0.002 - 0.003,
        );
        assert!(layer.impact(Impact {
            center,
            radius: 0.00072,
            depth: 0.00019
        }));
    }
    for lane in 0..8 {
        let y = (lane / 2) as f32 * 0.002 - 0.003 + (lane % 2) as f32 * 0.00036;
        for i in 0..128 {
            let x = (i as f32 - 64.) * 0.00008;
            assert!(layer.track(dir(x, y), dir(x + 0.00008, y), 0.00011, x));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sweep(
    close: Option<Res<CloseView>>,
    mut layers: Query<&mut Deformation>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    rivers: Query<&Rivers>,
    lod: Query<&TerrainLod>,
    settings: Res<SkySettings>,
    quality: Res<CloudQuality>,
    mut uploads: ResMut<Uploads>,
    mut run: Local<Run>,
    mut exit: MessageWriter<AppExit>,
) {
    if rivers.is_empty() || rivers.iter().any(Rivers::pending) {
        return;
    }
    if let Some(view) = &close {
        **camera = view.0;
        if lod.iter().any(TerrainLod::pending) && run.warm < 45 {
            return;
        }
        if run.pass > 0 && run.warm == 0 {
            for mut layer in &mut layers {
                damage(&mut layer);
            }
        }
        if run.pass > 0 && run.ms.len().is_multiple_of(6) && run.warm >= 45 {
            for mut layer in &mut layers {
                layer.weather(0.1, |_| 0.2);
            }
        }
    }
    if run.warm < 45 {
        *uploads = Uploads::default();
        run.warm += 1;
        return;
    }
    if let Some(t) = run.start.replace(Instant::now()) {
        run.ms.push(t.elapsed().as_secs_f64() * 1000.);
    }
    let n = lod.iter().map(|l| l.extra_vertices).sum();
    if n != run.previous {
        run.swaps += 1;
        run.previous = n;
    }
    run.peak = run.peak.max(n);
    let frame = run.ms.len();
    if frame == 240 {
        println!(
            "ground indexes {} changes in detail {}",
            lod.iter().filter(|l| l.ground().is_some()).count(),
            run.swaps
        );
        let worst = run
            .ms
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        println!(
            "sweep {} worst frame {} over 33ms {} new meshes {} payload bytes {} peak/frame {}",
            run.pass + 1,
            worst,
            run.ms.iter().filter(|&&ms| ms > 33.).count(),
            uploads.count,
            uploads.bytes,
            uploads.peak
        );
        run.ms.sort_by(f64::total_cmp);
        println!(
            "{} planets clouds {} peak extra {} frame ms p50 {:.2} p95 {:.2} p99 {:.2} max {:.2}",
            rivers.iter().count(),
            if !settings.clouds {
                "off"
            } else if *quality == CloudQuality::Fast {
                "fast"
            } else {
                "full"
            },
            run.peak,
            run.ms[119],
            run.ms[227],
            run.ms[237],
            run.ms[239]
        );
        if run.pass == 0 && (close.is_some() || std::env::args().any(|s| s == "--repeat")) {
            *run = Run {
                pass: 1,
                ..default()
            };
            return;
        }
        exit.write(AppExit::Success);
        return;
    }
    if close.is_some() {
        return;
    }
    let t = frame as f32 / 240.;
    let zoom = (t * std::f32::consts::PI).sin().powi(2);
    let dir = Quat::from_rotation_y(-1.8 + 0.22 * t) * Vec3::Z;
    let altitude = 6. * (0.015f32 / 6.).powf(zoom);
    **camera = Transform::from_translation(dir * (1. + altitude)).looking_at(Vec3::ZERO, Vec3::Y);
}
