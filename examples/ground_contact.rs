//! A single diagnostic tree on a hill. The camera repeatedly approaches and
//! retreats. Use --capture PATH to save a close view and exit.
use bevy::{
    camera::visibility::VisibilitySystems,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};
use bevy_planet_engine::prelude::*;

const RADIUS: f32 = 100.;
const TREE: UprightFootprint = UprightFootprint {
    base_radius: 0.00014,
    clearance_radius: 0.0008,
    clearance_height: 0.001,
    max_sink: 0.0003,
    max_drop: 0.0012,
    max_slope: 0.61,
    margin: 0.00001,
};

#[derive(Resource)]
struct Site {
    direction: Dir3,
    center: Vec3,
    capture: Option<String>,
}

#[derive(Component)]
struct Part(f32);

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PlanetPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (enable, zoom))
        .add_systems(
            PostUpdate,
            attach
                .after(TerrainRefinement)
                .before(VisibilitySystems::VisibilityPropagate),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut world = Preset::Temperate.world(42);
    world.profile.roughness = 0.15;
    let sampler = world.sampler(Body::Planet);
    // Pick once, entirely independently of the camera or displayed mesh.
    let probe = (0..4096)
        .find_map(|i| {
            let y = 1. - 2. * (i as f32 + 0.5) / 4096.;
            let (a, b) = (i as f32 * 2.3999631).sin_cos();
            let r = (1. - y * y).sqrt();
            let d = Dir3::new(Vec3::new(r * a, y, r * b)).ok()?;
            if y.abs() > 0.32 {
                return None;
            }
            let p = sampler.probe(d, TREE.clearance_radius)?;
            ((0.006..0.012).contains(&p.site.elevation)
                && p.moisture? > 0.42
                && p.max_depth == 0.
                && (0.10..0.27).contains(&p.slope)
                && p.rise < 0.0006
                && p.drop < TREE.max_drop)
                .then_some(p)
        })
        .expect("dry hillside");
    let direction = probe.site.direction;
    let side = direction.any_orthonormal_vector();
    commands.insert_resource(SkySettings {
        clouds: false,
        light_direction: (*direction + side).normalize(),
        ..default()
    });
    commands.insert_resource(Site {
        direction,
        center: probe.site.local_position(RADIUS, 0.),
        capture: std::env::args().skip_while(|a| a != "--capture").nth(1),
    });
    commands.spawn(CelestialBody::new(BodyKind::Planet(world), RADIUS, 1.));
    commands.spawn(Camera3d::default());
    // Standalone meshes allow same-frame updates after transform propagation.
    for (mesh, offset, color) in [
        (
            Mesh::from(Cylinder::new(0.014, 0.14)),
            0.07,
            Color::srgb(0.31, 0.16, 0.07),
        ),
        (
            Mesh::from(Cone::new(0.08, 0.2)),
            0.2,
            Color::srgb(0.05, 0.32, 0.15),
        ),
    ] {
        commands.spawn((
            Part(offset),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            })),
            Visibility::Hidden,
        ));
    }
}

fn enable(mut terrain: Query<&mut TerrainLod, Added<TerrainLod>>) {
    for mut lod in &mut terrain {
        lod.enable_ground_contacts();
    }
}

fn zoom(time: Res<Time>, site: Res<Site>, mut camera: Single<&mut Transform, With<Camera3d>>) {
    let up = *site.direction;
    let side = up.any_orthonormal_vector();
    let t = if site.capture.is_some() {
        0.
    } else {
        0.5 - 0.5 * (time.elapsed_secs() * 0.46).cos()
    };
    let distance = 1.2 * 64_f32.powf(t);
    let eye = site.center + (up * (0.6 + t) + side * 0.8).normalize() * distance;
    **camera = Transform::from_translation(eye).looking_at(site.center + up * 0.14, up);
}

fn attach(
    mut commands: Commands,
    site: Res<Site>,
    mut frames: Local<u32>,
    camera: Single<&GlobalTransform, (With<Camera3d>, Without<Part>)>,
    terrain: Single<(&GlobalTransform, &TerrainLod), Without<Part>>,
    mut parts: Query<(&Part, &mut Transform, &mut GlobalTransform, &mut Visibility)>,
) {
    let (model, lod) = *terrain;
    let eye = model
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    let seat = lod
        .ground()
        .and_then(|g| g.seat(site.direction, eye, TREE).ok());
    for (part, mut transform, mut global, mut visible) in &mut parts {
        let Some(hit) = seat else {
            *visible = Visibility::Hidden;
            continue;
        };
        let up = *site.direction;
        *transform = Transform::from_translation(model.transform_point(hit.position) + up * part.0)
            .with_rotation(Quat::from_rotation_arc(Vec3::Y, up));
        *global = GlobalTransform::from(*transform);
        *visible = Visibility::Visible;
    }
    if let Some(path) = &site.capture
        && !lod.pending()
        && lod.extra_vertices > 0
    {
        *frames += 1;
        if *frames == 30 {
            assert!(seat.is_some(), "test tree rejected");
            let path = path.clone();
            commands.spawn(Screenshot::primary_window()).observe(
                move |shot: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                    shot.image
                        .clone()
                        .try_into_dynamic()
                        .unwrap()
                        .into_rgb8()
                        .save(&path)
                        .unwrap();
                    exit.write(AppExit::Success);
                },
            );
        }
    }
}
