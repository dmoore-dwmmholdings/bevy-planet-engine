//! Click a planet or moon to redirect the courier. The destination follows its
//! rotation. Orange indicates water and cyan indicates solid ground.
//! The arcing transfer is a visual order preview, without collision avoidance.
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;

#[derive(Component)]
struct Ground(SurfaceSampler);

#[derive(Component)]
struct Courier;

#[derive(Resource)]
struct Order {
    body: Entity,
    direction: Dir3,
    start: Vec3,
    progress: f32,
}

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PlanetPlugin))
        .add_systems(Startup, setup)
        .add_systems(Update, (order, rotate, fly).chain())
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((Camera3d::default(), Transform::from_xyz(0., 0., 5.5)));
    commands.spawn(Starfield);
    let mut spawn = |body: CelestialBody, x: f32| {
        commands
            .spawn((
                Ground(body.sampler().unwrap()),
                body,
                Transform::from_xyz(x, 0., 0.),
            ))
            .id()
    };
    let home = spawn(CelestialBody::planet(42, 1., 1.), -1.35);
    spawn(CelestialBody::moon(7, 0.54, 0.02), 1.35);
    let start = Vec3::new(0., 1., 1.);
    commands.spawn((
        Courier,
        Mesh3d(meshes.add(Sphere::new(0.06))),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            ..default()
        })),
        Transform::from_translation(start),
    ));
    commands.insert_resource(Order {
        body: home,
        direction: Dir3::Z,
        start,
        progress: 0.,
    });
}

fn order(
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    bodies: Query<(Entity, &CelestialBody, &GlobalTransform), With<Ground>>,
    courier: Single<&Transform, With<Courier>>,
    mut target: ResMut<Order>,
) {
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Ok(ray) = camera.0.viewport_to_world(camera.1, cursor) else {
        return;
    };
    if let Some((body, hit)) = bodies
        .iter()
        .filter_map(|(id, b, pose)| Some((id, b.map_hit(pose, ray)?)))
        .min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))
    {
        *target = Order {
            body,
            direction: hit.direction,
            start: courier.translation,
            progress: 0.,
        };
    }
}

fn rotate(time: Res<Time>, mut bodies: Query<&mut Transform, With<Ground>>) {
    for mut pose in &mut bodies {
        pose.rotate_y(time.delta_secs() * 0.08);
    }
}

fn fly(
    time: Res<Time>,
    mut order: ResMut<Order>,
    bodies: Query<(&CelestialBody, &Ground, &Transform), Without<Courier>>,
    mut courier: Single<(&mut Transform, &MeshMaterial3d<StandardMaterial>), With<Courier>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok((body, ground, pose)) = bodies.get(order.body) else {
        return;
    };
    let site = ground.0.site(order.direction);
    // Both roots are unparented. For a nested root, use its propagated GlobalTransform.
    let destination = pose.transform_point(site.local_position(body.radius, 0.12));
    order.progress = (order.progress + time.delta_secs() / 1.5).min(1.);
    let t = order.progress;
    courier.0.translation = order.start.lerp(destination, t) + Vec3::Z * (4. * t * (1. - t));
    if let Some(mut material) = materials.get_mut(&courier.1.0) {
        material.base_color = if site.depth > 0. {
            Color::srgb(1., 0.32, 0.02)
        } else {
            Color::srgb(0., 1., 1.)
        };
    }
}
