use super::*;
use bevy::camera::visibility::NoFrustumCulling;
use bevy_planet_engine::material::Surface;

pub(crate) fn run(mut app: App, native: bool) -> AppExit {
    let capture = app.world().resource::<Playback>().capture.is_some();
    super::super::playback::install(&mut app, native);
    if capture {
        app.add_systems(
            PostStartup,
            |mut commands: Commands, scene: Single<Entity, With<Camera3d>>| {
                commands.entity(*scene).insert(bevy::ui::IsDefaultUiCamera);
            },
        );
    }
    bench::install(&mut app);
    app.insert_resource(Capture(capture));
    app.insert_resource(if native {
        CloudQuality::Full
    } else {
        CloudQuality::Fast
    })
    .add_systems(Startup, setup)
    .add_systems(Update, (drive, reseat, display, hud).chain())
    .run()
}

#[derive(Resource)]
struct Capture(bool);

#[derive(Component)]
enum Actor {
    Tank(usize),
    Shadow(usize),
    Route(usize),
    Flag,
    Incoming,
    Flash,
    Rock(usize),
    Rain(usize),
}
#[derive(Component)]
struct Readout;
#[derive(Component)]
struct Tree(Vec2);

fn reseat(
    mission: Single<(&Mission, &Deformation)>,
    mut trees: Query<(&Tree, &mut Transform, &mut Visibility)>,
    mut cursor: Local<Option<TerrainRevision>>,
) {
    let (m, layer) = *mission;
    if *cursor == Some(layer.revision()) {
        return;
    }
    for (tree, mut pose, mut visibility) in &mut trees {
        let d = m.dir(tree.0);
        let site = layer.site(&m.base, d);
        pose.translation = *d * (1. + site.elevation);
        visibility.set_if_neq(if site.depth > 0. {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    *cursor = Some(layer.revision());
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    materials: Res<Assets<Surface>>,
    mut sky: ResMut<SkySettings>,
) {
    let marks = Deformation::default();
    let m = Mission::new(&marks);
    sky.animate = false;
    sky.light_direction = m.frame * Vec3::new(-0.56, -0.52, 0.64).normalize();
    let palette = PropPalette::new(
        &materials,
        [
            Color::srgb_u8(28, 33, 35),
            Color::srgb_u8(53, 76, 79),
            Color::srgb_u8(225, 207, 154),
            Color::srgb_u8(242, 96, 25),
            Color::srgb_u8(87, 58, 39),
            Color::srgb_u8(34, 62, 48),
            Color::srgb_u8(68, 91, 54),
            Color::srgb_u8(94, 114, 66),
        ],
    );
    // Two-tone conifers with a common trunk. Instance the shared meshes.
    let crown = |r, h, z| {
        Mesh::from(Cone::new(r, h))
            .rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
            .translated_by(Vec3::Z * z)
    };
    let mut branches = crown(1.4, 2.6, 2.2);
    branches.merge(&crown(1.16, 2.6, 3.15)).unwrap();
    let canopy = meshes.add(branches);
    let tip = meshes.add(crown(0.92, 2.5, 4.05));
    let trunk = meshes.add(Mesh::from(Cuboid::new(0.38, 0.38, 2.2)).translated_by(Vec3::Z * 0.5));
    for (i, (p, size)) in trees(&m.tile).enumerate() {
        let pose = Transform {
            translation: m.point(&marks, p),
            rotation: m.frame,
            scale: Vec3::splat(size * CELL),
        };
        let parent = commands.spawn((Tree(p), pose, Visibility::Inherited)).id();
        for (h, c) in [(&canopy, 5 + i % 2), (&tip, 6 + i % 2), (&trunk, 4)] {
            commands.spawn((ChildOf(parent), Mesh3d(h.clone()), palette.material(c)));
        }
    }
    // Striped depth poles mark the edge of the surveyed ford.
    let post = meshes.add(Cuboid::new(0.29, 0.29, 0.7));
    for x in [-3.8, 3.8] {
        for y in [-5., 5.] {
            let p = Vec2::new(x, y);
            let anchor = commands
                .spawn((
                    Tree(p),
                    Transform::from_translation(m.point(&marks, p))
                        .with_rotation(m.frame)
                        .with_scale(Vec3::splat(CELL)),
                    Visibility::Inherited,
                ))
                .id();
            for j in 0..4 {
                commands.spawn((
                    ChildOf(anchor),
                    Mesh3d(post.clone()),
                    palette.material(2 + j % 2),
                    Transform::from_xyz(0., 0., j as f32 * 0.7),
                ));
            }
        }
    }
    let bodies = crossing::vehicle().map(|mesh| meshes.add(mesh));
    let dark = plain.add(StandardMaterial {
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    for i in 0..COUNT {
        let tank = commands
            .spawn((Actor::Tank(i), Transform::default(), Visibility::Inherited))
            .id();
        for (j, mesh) in bodies.iter().enumerate() {
            commands.spawn((ChildOf(tank), Mesh3d(mesh.clone()), palette.material(j)));
        }
        commands.spawn((
            Actor::Shadow(i),
            Mesh3d(meshes.add(crossing::shadow_mesh())),
            MeshMaterial3d(dark.clone()),
            NoFrustumCulling,
        ));
    }
    let route = MeshMaterial3d(plain.add(StandardMaterial {
        unlit: true,
        base_color: Color::linear_rgb(0.16, 1.7, 1.4),
        ..default()
    }));
    let dash = meshes.add(Cuboid::new(1.1, 0.26, 0.09));
    for i in 0..74 {
        commands.spawn((Actor::Route(i), Mesh3d(dash.clone()), route.clone()));
    }
    let ring = Mesh::from(Torus::new(2.45, 2.85))
        .rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
    commands.spawn((Actor::Flag, Mesh3d(meshes.add(ring)), route));
    let hot = MeshMaterial3d(plain.add(StandardMaterial {
        unlit: true,
        base_color: Color::linear_rgb(16., 4., 0.5),
        alpha_mode: AlphaMode::Add,
        ..default()
    }));
    let sphere = meshes.add(Sphere::new(1.).mesh().ico(1).unwrap());
    for a in [Actor::Flash, Actor::Incoming] {
        commands.spawn((a, Mesh3d(sphere.clone()), hot.clone()));
    }
    for i in 0..52 {
        commands.spawn((Actor::Rock(i), Mesh3d(sphere.clone()), palette.material(4)));
    }
    // Reuse one batch of streaks in layers driven by the storm clock.
    let mut drops = Mesh::from(Cuboid::new(0.022, 0.65, 0.022));
    for n in 1..165 {
        let i = n as f32;
        let offset = Vec3::new(
            ((i * 0.41421357).fract() - 0.5) * 52.,
            ((i * 0.7320508).fract() - 0.5) * 10.,
            (i * 0.618034).fract() * 8.,
        );
        drops
            .merge(
                &Mesh::from(Cuboid::new(0.018, 0.52 + (i * 1.37).fract() * 0.36, 0.018))
                    .rotated_by(Quat::from_rotation_z(0.28))
                    .translated_by(offset),
            )
            .unwrap();
    }
    let rain = meshes.add(drops);
    let grey = MeshMaterial3d(plain.add(StandardMaterial {
        base_color: Color::srgba(0.78, 0.86, 0.98, 0.38),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    }));
    for k in 0..5 {
        commands.spawn((Actor::Rain(k), Mesh3d(rain.clone()), grey.clone()));
    }
    commands.spawn((
        CelestialBody::new(BodyKind::Planet(world()), 1., 1.).with_resolution(196),
        m,
        marks,
        palette,
    ));
    for top in [true, false] {
        let controls = "Left click  Move     Right click  Strike     F  Fire ahead     Tab  Camera     Space  Pause     R  Restart";
        let mut entity = commands.spawn((
            Text::new(if top { "" } else { controls }),
            TextFont::from_font_size(if top { 18. } else { 15. }),
            TextColor(if top {
                Color::srgb_u8(157, 244, 224)
            } else {
                Color::srgb_u8(222, 231, 232)
            }),
            BackgroundColor(Color::srgba(0.028, 0.052, 0.063, 0.86)),
            Node {
                position_type: PositionType::Absolute,
                left: px(24),
                max_width: percent(94.),
                top: if top { px(24) } else { auto() },
                bottom: if top { auto() } else { px(24) },
                padding: UiRect::axes(px(16), px(10)),
                ..default()
            },
        ));
        if top {
            entity.insert(Readout);
        }
    }
}

fn drive(
    mut play: ResMut<Playback>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    mission: Single<(&mut Mission, &mut Deformation)>,
) {
    let (mut m, mut layer) = mission.into_inner();
    if keys.just_pressed(KeyCode::KeyR) || (!m.manual && play.time >= 32.) {
        m.reset(&mut layer);
        play.time = 0.;
    }
    if keys.just_pressed(KeyCode::Tab) {
        m.view = (m.view + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        let p = m.course.at(23.);
        m.fire(p, true);
    }
    let fire = buttons.just_pressed(MouseButton::Right);
    if fire || buttons.just_pressed(MouseButton::Left) {
        if let Some(cursor) = window.cursor_position()
            && let Some(size) = camera.0.logical_viewport_size()
            && let Ok(ray) = camera
                .0
                .viewport_to_world(camera.1, cursor * size / window.size())
            && let Some(hit) = m.tile.raycast(ray, 0.08)
        {
            let p = m.grid_pos(hit.point);
            if fire {
                m.fire(p, true);
            } else {
                m.order(p);
            }
        } else {
            let tick = m.tick;
            m.notice = Some((tick + 60, "Outside survey area"));
        }
    }
    // Seek captures through the identical fixed steps used for live playback.
    let end = (play.time / STEP + 0.0001) as u32;
    while m.tick < end {
        m.advance(&mut layer);
    }
}

fn vehicle(m: &Mission, layer: &Deformation, i: usize) -> Transform {
    let d = -(i as f32) * GAP;
    let pos = m.course.at(d);
    let dir = m.heading(d);
    let samples: [Vec3; 6] = std::array::from_fn(|j| {
        let x = (j / 2) as f32 - 1.;
        let side = (j % 2) as f32 * 2. - 1.;
        m.point(
            layer,
            pos + (dir * x * 3.2 + dir.perp() * 1.82 * side) * UNIT / CELL,
        )
    });
    let along = (samples[4] + samples[5] - samples[0] - samples[1]).normalize();
    let up = along.cross(samples[3] - samples[2]).normalize();
    let center = m.point(layer, pos);
    let lift = samples
        .iter()
        .map(|p| (*p - center).dot(up))
        .fold(0., f32::max);
    Transform {
        translation: center + up * (lift - UNIT * 0.04),
        rotation: Quat::from_mat3(&Mat3::from_cols(along, up.cross(along), up)).normalize(),
        scale: Vec3::splat(UNIT),
    }
}
fn display(
    mission: Single<(&Mission, &Deformation)>,
    mut camera: Single<&mut Transform, (With<Camera3d>, Without<Actor>)>,
    mut actors: Query<(&Actor, &mut Transform, &mut Visibility, Option<&Mesh3d>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut sky: ResMut<SkySettings>,
) {
    let (m, layer) = *mission;
    let t = m.tick as f32 * STEP;
    let rain = m.rain();
    let lead = m.course.at(0.);
    let (focus, offset) = match m.view {
        1 => (Vec2::ZERO, Vec3::new(0., -36., 147.)),
        2 => (lead, Vec3::new(-16., -20., 13.)),
        _ => (lead - Vec2::new(5., 0.), Vec3::new(-11., -39., 41.)),
    };
    let aim = m.point(layer, focus);
    **camera = Transform::from_translation(aim + m.frame * offset * CELL)
        .looking_at(aim, m.frame * Vec3::Z);
    sky.seconds = t;
    sky.light_direction = m.frame * Vec3::new(-0.56, -0.52, 0.64 - 0.36 * rain).normalize();
    let vehicles: [_; COUNT] = std::array::from_fn(|i| vehicle(m, layer, i));
    let (age, target) = m.shot.map_or((-100., Vec3::ZERO), |(tick, _, p)| {
        (t - tick as f32 * STEP, p)
    });
    for (actor, mut tr, mut visibility, mesh) in &mut actors {
        // Prepare the additive and rain pipelines during startup by
        // drawing tiny occluded instances below the soil.
        if matches!(actor, Actor::Incoming | Actor::Rain(0)) && m.shot.is_none() && m.tick < 120 {
            tr.translation = aim - m.frame * Vec3::Z * 5. * CELL;
            tr.rotation = Quat::IDENTITY;
            tr.scale = Vec3::splat(0.01 * CELL);
            visibility.set_if_neq(Visibility::Inherited);
            continue;
        }
        let show = match *actor {
            Actor::Tank(i) => {
                *tr = vehicles[i];
                true
            }
            Actor::Shadow(i) => {
                let pose = vehicles[i];
                tr.translation = pose.translation;
                let mut mesh = meshes.get_mut(&mesh.unwrap().0).unwrap();
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(points)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
                else {
                    unreachable!()
                };
                for (j, p) in points.iter_mut().enumerate() {
                    let a = pose.transform_point(Vec3::new(
                        (j % 19) as f32 * 0.7 - 5.,
                        (j / 19) as f32 * 0.69 - 3.,
                        0.,
                    ));
                    let d = Dir3::new(a).unwrap();
                    *p = (*d * (1. + m.shadow_height(a) + 0.000006) - pose.translation).to_array();
                }
                true
            }
            Actor::Route(i) => {
                let ahead = 5. + i as f32 * 2.6 - (m.course.head % 2.6);
                let visible = !m.stopped && m.course.head + ahead < m.course.end - 3.;
                if visible {
                    let p = m.course.at(ahead);
                    let h = m.heading(ahead);
                    tr.translation = layer.site(&m.base, m.dir(p)).local_position(1., 0.000045);
                    tr.rotation = m.frame * Quat::from_rotation_z(h.y.atan2(h.x));
                    tr.scale = Vec3::splat(CELL);
                }
                visible
            }
            Actor::Flag => {
                tr.translation = layer
                    .site(&m.base, m.dir(m.goal))
                    .local_position(1., CELL * 0.7);
                tr.rotation = m.frame;
                tr.scale = Vec3::splat(CELL);
                true
            }
            Actor::Incoming => {
                let v = m.frame * Vec3::new(-0.4, 0.13, 1.);
                tr.translation = target - v * age * 0.009;
                tr.rotation = Quat::from_rotation_arc(Vec3::Z, v.normalize());
                tr.scale = Vec3::new(0.22, 0.22, 3.8) * CELL;
                (-0.8..0.).contains(&age)
            }
            Actor::Flash => {
                tr.translation = target;
                tr.scale = Vec3::splat(0.00055 * (1. - age / 0.25).max(0.));
                (0.0..0.25).contains(&age)
            }
            Actor::Rock(i) => {
                let a = i as f32 * 2.39996;
                let v = 0.95 + 0.46 * (a * 8.).cos();
                tr.translation = target
                    + m.frame
                        * Vec3::new(a.cos() * v, a.sin() * v, 1.5 + v - 2.2 * age)
                        * age
                        * 0.001;
                tr.scale = Vec3::splat(0.45 * UNIT * (1. - age * 0.86).max(0.));
                (0.0..1.15).contains(&age)
            }
            Actor::Rain(k) => {
                // Limit distance to the near plane even when a streak passes
                // directly across the lens. Batches loop outside the frustum.
                let h = (k as f32 * 10. - t * 53.).rem_euclid(50.) - 25.;
                tr.translation = camera.transform_point(Vec3::new(-h * 0.28, h, -32.) * CELL);
                tr.rotation = camera.rotation;
                tr.scale = Vec3::splat(CELL);
                rain > 0.05
            }
        };
        visibility.set_if_neq(if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn hud(
    mission: Single<(&Mission, &Deformation)>,
    play: Res<Playback>,
    capture: Res<Capture>,
    mut text: Single<&mut Text, With<Readout>>,
) {
    let (m, layer) = *mission;
    let state = if m.shot.is_some_and(|(tick, _, _)| tick > m.tick) {
        "Incoming fire"
    } else if let Some((expiry, msg)) = m.notice
        && expiry > m.tick
    {
        msg
    } else if m.stopped {
        "Holding · choose another route"
    } else if m.course.head >= m.course.end {
        "Arrived"
    } else if layer.site(&m.base, m.dir(m.course.at(0.))).depth > 0. {
        "Crossing river"
    } else if m.rain() > 0.1 {
        "Rain front"
    } else {
        "En route"
    };
    let s = format!(
        "CONVOY   /   {state}     {:.0} m remaining{}",
        (m.course.end - m.course.head) * CELL * m.base.surface().physical_radius(),
        if play.paused && !capture.0 {
            "    PAUSED"
        } else {
            ""
        }
    );
    if text.0 != s {
        text.0 = s;
    }
}
