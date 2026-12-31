//! Run with --moon for barren terrain, --debug for the rejection overlay,
//! or --capture PATH to save the refined view and exit. Space toggles props,
//! D toggles diagnostics, L cycles light, F toggles the flashlight, and
//! arrows orbit and zoom. --scales compares four sizes with two proxies.
//! --night, --dusk, --torch, --off and --distance N set the initial view.
//! With --capture, add --frames N for frame intervals after warmup or
//! --batches to inspect direct opaque batches instead of indirect submission.
//! I toggles the interactive target. B clears a building site, H destroys a tree,
//! S saves removals in memory, R reloads them, and U restores the target.
//! --symbols forces fallback symbols. With --offscreen --capture PATH,
//! --full selects 3024x1898 and --sweep orbits between 15 and 50 units.
mod attachment;
use attachment::*;
mod gameplay;
mod recipes;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
    window::PrimaryWindow,
};
use bevy_planet_engine::material::Surface;
use bevy_planet_engine::{prelude::*, scatter::*};
use recipes::*;

const R: f32 = 100.;

#[derive(Resource)]
struct Patch {
    population: Population,
    anchors: Vec<Vec3>,
    rotations: Vec<Quat>,
    center: Vec3,
    records: Vec<Candidate>,
    rejected: [usize; 6],
    debug: bool,
    visible: bool,
    angle: f32,
    capture: Option<String>,
    target: Option<Handle<Image>>,
    distance: f32,
    light: usize,
    torch: bool,
    scales: bool,
    samples: usize,
    sweep: bool,
    symbols: bool,
    extent: UVec2,
}

#[derive(Component)]
struct Part {
    index: usize,
    offset: Vec3,
    scale: Vec3,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MarkerUpdates;

fn schedule_markers(app: &mut App) {
    app.configure_sets(
        PostUpdate,
        MarkerUpdates
            .after(PropPresentation)
            .before(bevy::ui::UiSystems::Prepare)
            .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(PostUpdate, gameplay::fallbacks.in_set(MarkerUpdates));
}

fn main() {
    let mut app = App::new();
    app.add_plugins((DefaultPlugins, PlanetPlugin));
    if std::env::args().any(|a| a == "--batches") {
        use bevy::render::{Render, RenderApp, RenderSystems};
        app.sub_app_mut(RenderApp)
            .add_systems(Render, report_batches.in_set(RenderSystems::Cleanup));
    }
    schedule_markers(&mut app);
    app.add_systems(Startup, setup)
        .init_resource::<ViewStats>()
        .add_systems(Update, (controls, enable_contacts))
        .add_systems(
            Update,
            gameplay::actions.run_if(resource_exists::<gameplay::Demo>),
        )
        .add_systems(
            PostUpdate,
            (
                gameplay::locate.run_if(resource_exists::<gameplay::Demo>),
                update_hud,
            )
                .in_set(MarkerUpdates),
        )
        .add_systems(PostUpdate, display.in_set(PropPresentation))
        .add_systems(PostUpdate, capture.after(PropPresentation))
        .run();
}

// Disable indirect draws only for this diagnostic to make the direct
// opaque batches countable in Bevy's main view.
fn report_batches(
    phases: Res<
        bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::core_3d::Opaque3d>,
    >,
    mut previous: Local<Option<(usize, usize, usize)>>,
) {
    for phase in phases.values() {
        let direct = phase
            .batchable_meshes
            .values()
            .filter(|bin| !bin.entities().is_empty());
        let instances = direct
            .clone()
            .map(|bin| bin.entities().len())
            .sum::<usize>();
        let single = phase
            .unbatchable_meshes
            .values()
            .map(|bin| bin.entities.len())
            .sum::<usize>();
        let snapshot = (
            instances + single,
            direct.count() + single,
            phase.multidrawable_meshes.len(),
        );
        if *previous != Some(snapshot) {
            println!(
                "Opaque instances {}, direct batches {}, multidraw sets {}",
                snapshot.0, snapshot.1, snapshot.2
            );
            *previous = Some(snapshot);
        }
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    materials: Res<Assets<Surface>>,
) {
    let mut world = Preset::Temperate.world(42);
    world.profile.roughness = 0.15;
    let moon = std::env::args().any(|a| a == "--moon");
    let body = if moon { Body::Moon } else { Body::Planet };
    let sampler = world.sampler(body);
    let focus = focus(&sampler, body);
    let cells = Cell::covering(focus, 0.028);
    let option = |key: &str| std::env::args().skip_while(|a| a != key).nth(1);
    let flag = |key: &str| std::env::args().any(|a| a == key);
    let scales = flag("--scales") && !moon;
    let recipe = PopulationRecipe::new(&world, body, u32::from(moon), R, layers(body), 2);
    let mut patch = Patch {
        population: Population::new(recipe.clone()),
        anchors: vec![],
        rotations: Vec::new(),
        center: sampler.site(focus).local_position(R, 0.),
        records: Vec::new(),
        rejected: [0; 6],
        debug: std::env::args().any(|a| a == "--debug"),
        visible: !flag("--off"),
        light: if flag("--night") {
            2
        } else if flag("--dusk") {
            1
        } else {
            0
        },
        torch: flag("--torch"),
        scales,
        symbols: flag("--symbols") && !scales,
        sweep: flag("--sweep"),
        extent: if flag("--full") {
            UVec2::new(3024, 1898)
        } else {
            UVec2::new(1280, 720)
        },
        samples: option("--frames").map_or(0, |n| n.parse().unwrap()),
        distance: option("--distance")
            .map_or(if scales { 2.1 } else { 4.56 }, |n| n.parse().unwrap()),
        angle: 0.,
        target: None,
        capture: std::env::args().skip_while(|a| a != "--capture").nth(1),
    };
    let batch = recipe.batch(
        &cells,
        |c| evaluate(&sampler, c),
        |_, reason| {
            let index = match reason {
                Rejection::Site(Veto::Water) => 0,
                Rejection::Site(Veto::Slope) => 1,
                Rejection::Site(Veto::Support) => 2,
                Rejection::Site(Veto::Habitat) => 3,
                Rejection::EarlierLayer | Rejection::Spacing => 4,
                Rejection::Density => 5,
                Rejection::Invalid => panic!("invalid recipe"),
            };
            patch.rejected[index] += 1;
        },
    );
    patch.population.install(batch).unwrap();
    patch.records = patch.population.generated().collect();
    gameplay::setup(
        &mut commands,
        &patch,
        &sampler,
        focus,
        flag("--interactive"),
    );
    if scales {
        // A separate reference row with fixed absolute sizes. These are
        // diagnostic anchors, never modifications to the generated records.
        let mut row = vec![patch.records[0]; 6];
        let right = focus.cross(focus.any_orthonormal_vector());
        for (i, c) in row.iter_mut().enumerate() {
            c.direction = Dir3::new(*focus + right * (i as f32 - 2.5) * 0.0038).unwrap();
            c.id.layer = if i < 4 { TREE } else { BOULDER };
            c.yaw = 0.;
            c.variant = 0.;
        }
        patch.records = row;
    }
    patch.anchors = patch
        .records
        .iter()
        .map(|c| sampler.site(c.direction).local_position(1., 0.))
        .collect();
    patch.rotations = patch
        .records
        .iter()
        .map(|&c| {
            if scales {
                Quat::from_rotation_arc(Vec3::Y, *c.direction)
            } else {
                orientation(&sampler, c)
            }
        })
        .collect();
    commands.insert_resource(SkySettings {
        clouds: false,
        ..default()
    });
    let kind = if moon {
        BodyKind::Moon(world)
    } else {
        BodyKind::Planet(world)
    };

    let mut camera = commands.spawn((Camera3d::default(), IsDefaultUiCamera));
    if flag("--offscreen") && patch.capture.is_some() {
        let image = images.add(Image::new_target_texture(
            patch.extent.x,
            patch.extent.y,
            bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb,
            None,
        ));
        camera.insert(bevy::camera::RenderTarget::from(image.clone()));
        patch.target = Some(image);
    }
    if flag("--batches") {
        camera.insert(bevy::render::view::NoIndirectDrawing);
    }
    let trunk = meshes.add(Cylinder::new(0.014, 0.14));
    let mut crown = Cone::new(0.08, 0.13)
        .mesh()
        .resolution(8)
        .build()
        .translated_by(Vec3::Y * -0.035);
    for (radius, height, y) in [(0.064, 0.113, 0.004), (0.043, 0.1, 0.05)] {
        crown
            .merge(
                &Cone::new(radius, height)
                    .mesh()
                    .resolution(8)
                    .build()
                    .translated_by(Vec3::Y * y),
            )
            .unwrap();
    }
    crown.duplicate_vertices();
    crown.compute_flat_normals();
    let cone = meshes.add(crown);
    let sprig = Sphere::new(1.).mesh().ico(0).unwrap();
    let mut shrub = sprig.clone().scaled_by(Vec3::new(0.6, 1., 0.65));
    for x in [-0.46, 0.46] {
        shrub
            .merge(
                &sprig
                    .clone()
                    .scaled_by(Vec3::splat(0.55))
                    .translated_by(Vec3::new(x, -0.22, 0.1)),
            )
            .unwrap();
    }
    shrub.duplicate_vertices();
    shrub.compute_flat_normals();
    let lump = meshes.add(shrub);
    let mut rock = Sphere::new(1.).mesh().ico(1).unwrap();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(vertices)) =
        rock.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for [x, y, z] in vertices {
            let weight = 0.88 + 0.12 * (13. * *x + 7. * *z + 2. * *y).sin();
            *x *= weight;
            *y = (*y * weight).min(0.72);
            *z *= weight;
        }
    }
    rock.duplicate_vertices();
    rock.compute_flat_normals();
    let rock = meshes.add(rock);
    let palette = [
        [0.32, 0.20, 0.10],
        [0.08, 0.27, 0.16],
        [0.14, 0.36, 0.2],
        [0.39, 0.47, 0.17],
        [0.49, 0.55, 0.21],
        [0.38, 0.36, 0.33],
        [0.52, 0.5, 0.46],
        [0.88, 0.58, 0.20],
        [0.85, 0.81, 0.69],
    ]
    .map(|[r, g, b]| Color::srgb(r, g, b));
    let palette = PropPalette::new(&materials, palette);
    let cube = meshes.add(Cuboid::from_size(Vec3::ONE));
    for (index, &c) in patch.records.iter().enumerate() {
        let size = if scales { row_scale(index) } else { scale(c) };
        let variant = usize::from(c.variant > 0.5);
        let mut part = |mesh: &Handle<Mesh>, color: usize, y: f32, dimensions: Vec3| {
            commands.spawn((
                Part {
                    index,
                    offset: Vec3::Y * y * size,
                    scale: dimensions * size,
                },
                Mesh3d(mesh.clone()),
                palette.material(color),
                Visibility::Hidden,
            ));
        };
        if scales && index >= 4 {
            if index == 4 {
                part(&cube, 7, 0.034, Vec3::new(0.05, 0.092, 0.05));
            } else {
                part(&cube, 8, 0.07, Vec3::new(0.21, 0.22, 0.16));
            }
            continue;
        }
        match c.id.layer {
            TREE => {
                part(&trunk, 0, 0.07, Vec3::ONE);
                part(&cone, 1 + variant, 0.2, Vec3::ONE);
            }
            BRUSH => part(&lump, 3 + variant, 0.028, Vec3::new(0.055, 0.051, 0.041)),
            BOULDER => part(&rock, 5 + variant, 0.018, Vec3::new(0.08, 0.06, 0.054)),
            _ => unreachable!(),
        }
    }
    commands.spawn((
        Hud,
        Text::default(),
        TextFont::from_font_size(16.),
        TextColor(Color::WHITE),
        BackgroundColor(Color::srgba(0.025, 0.04, 0.045, 0.88)),
        Node {
            position_type: PositionType::Absolute,
            left: px(20),
            top: px(20),
            padding: UiRect::all(px(12)),
            ..default()
        },
    ));
    commands.spawn((
        CelestialBody::new(kind, R, 1.),
        palette,
        CanopyMask::default(),
    ));
    commands.insert_resource(patch);
}

fn row_scale(index: usize) -> f32 {
    [0.1 / 0.3, 0.2 / 0.3, 1., 0.5 / 0.3, 1., 1.][index]
}

fn enable_contacts(mut terrain: Query<&mut TerrainLod, Added<TerrainLod>>) {
    for mut lod in &mut terrain {
        lod.enable_ground_contacts();
    }
}

fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    mut sky: ResMut<SkySettings>,
    mut beam: ResMut<SurfaceLight>,
    window: Single<&Window, With<PrimaryWindow>>,
    (time, frame): (Res<Time>, Res<bevy::diagnostic::FrameCount>),
    mut patch: ResMut<Patch>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
) {
    if keys.just_pressed(KeyCode::Space) {
        patch.visible = !patch.visible;
    }
    if keys.just_pressed(KeyCode::KeyD) {
        patch.debug = !patch.debug;
    }
    if keys.just_pressed(KeyCode::KeyL) {
        patch.light = (patch.light + 1) % 3;
    }
    if keys.just_pressed(KeyCode::KeyF) {
        patch.torch = !patch.torch;
    }
    let zoom =
        i32::from(keys.pressed(KeyCode::ArrowDown)) - i32::from(keys.pressed(KeyCode::ArrowUp));
    patch.distance = (patch.distance * (zoom as f32 * time.delta_secs()).exp()).clamp(1.2, 80.);
    let turn =
        i32::from(keys.pressed(KeyCode::ArrowRight)) - i32::from(keys.pressed(KeyCode::ArrowLeft));
    patch.angle += turn as f32 * time.delta_secs();
    if patch.sweep {
        let t = frame.0 as f32 * std::f32::consts::TAU / 250.;
        patch.distance = 32.5 - 17.5 * t.cos();
        patch.angle = t * 0.5;
    }
    let up = patch.center.normalize();
    let side = Quat::from_axis_angle(up, patch.angle) * up.any_orthonormal_vector();
    sky.light_direction = match patch.light {
        0 => (up + side * 0.8).normalize(),
        1 => up.cross(side).normalize(),
        _ => -up,
    };
    beam.cursor = if !patch.torch {
        None
    } else if patch.capture.is_some() {
        Some(if patch.target.is_some() {
            patch.extent.as_vec2() * 0.5
        } else {
            window.physical_size().as_vec2() * 0.5
        })
    } else {
        window.physical_cursor_position()
    };
    let elevation: f32 = if patch.scales { 0.45 } else { 0.9 };
    let aim = patch.center + up * if patch.scales { 0.14 } else { 0. };
    **camera = Transform::from_translation(
        aim + (side * elevation.cos() + up * elevation.sin()) * patch.distance,
    )
    .looking_at(aim, up);
}

#[derive(Resource, Default)]
struct ViewStats {
    fallbacks: Vec<(Vec2, u32)>,
    compact: bool,
    counts: [usize; 3],
    failed: [usize; 4],
}
#[derive(Default)]
struct Capture {
    frames: usize,
    times: Vec<f32>,
}

type ViewFilter = (With<Camera3d>, Without<Part>);

fn model_legible(layer: u32, diameter: f32, grow: f32) -> bool {
    grow > 0.02 && (layer == BRUSH || diameter * grow >= 3.)
}

#[test]
fn blockers_keep_symbols_through_zoom_reversals() {
    for layer in [TREE, BOULDER] {
        let mut detail = PropDetail::default();
        for px in [4., 4.6, 5., 12., 5., 4.6, 4.] {
            let grow = detail.update(px, 0.);
            assert_eq!(model_legible(layer, px, grow), px == 12.);
        }
    }
}

fn display(
    patch: Res<Patch>,
    mut detail: Local<Vec<PropDetail>>,
    mut stats: ResMut<ViewStats>,
    mut mask: Single<&mut CanopyMask>,
    camera: Single<(&Camera, &GlobalTransform), ViewFilter>,
    terrain: Single<(&GlobalTransform, &TerrainLod), Without<Part>>,
    mut parts: Query<(&Part, &mut Transform, &mut GlobalTransform, &mut Visibility)>,
) {
    let (model, lod) = *terrain;
    let (lens, camera) = *camera;
    let pixels = lens.physical_viewport_size().unwrap_or_default().y as f32
        * lens.clip_from_view().y_axis.y.abs();
    mask.begin(Dir3::new(patch.center).unwrap(), 0.08);
    detail.resize(patch.records.len(), PropDetail::default());
    let eye = model
        .affine()
        .inverse()
        .transform_point3(camera.translation());
    let mut counts = [0usize; 3];
    let mut failed = [0usize; 4];
    let seats: Vec<_> = patch
        .records
        .iter()
        .enumerate()
        .map(|(index, &c)| {
            if !patch.visible
                || patch.symbols
                || (!patch.scales && patch.population.get(c.id).is_none())
            {
                return None;
            }
            let mut f = shape(c);
            let pixels_across = pixels * f.clearance_radius
                / eye
                    .distance(*c.direction * (patch.center.length() / R))
                    .max(0.001);
            let grow = if patch.scales {
                row_scale(index) / scale(c)
            } else {
                detail[index].update(pixels_across, c.display_rank)
            };
            // Keep the blocker symbol through the subpixel part of either
            // transition. The seat and fallback paths are mutually exclusive.
            if !patch.scales && !model_legible(c.id.layer, pixels_across, grow) {
                return None;
            }
            let original = f.clearance_radius;
            f.base_radius *= grow;
            f.clearance_radius *= grow;
            f.max_sink *= grow;
            f.max_drop *= grow;
            f.clearance_height *= grow;
            f.margin *= grow;
            if patch.scales && index >= 4 {
                f.base_radius = if index == 4 { 0.00036 } else { 0.00133 };
                f.clearance_radius = f.base_radius;
                f.max_sink = if index == 4 { 0.0006 } else { 0.0014 };
                f.clearance_height = 0.003;
                f.max_drop = 0.0015;
            }
            let rotation = patch.rotations[index];
            let ground = lod.ground()?;
            let contact = if patch.scales || c.id.layer == TREE {
                ground.seat(c.direction, eye, f)
            } else {
                seat_low_model(ground, c, eye, rotation, f)
            };
            match contact {
                Ok(seat) => {
                    if c.id.layer == TREE {
                        mask.stamp(c.direction, original, grow);
                    }
                    counts[c.id.layer as usize - 1] += 1;
                    Some((
                        if patch.scales { 1. } else { grow },
                        model.transform_point(seat.position),
                        rotation,
                    ))
                }
                Err(reason) => {
                    failed[match reason {
                        ContactError::Shoreline => 0,
                        ContactError::Steep => 1,
                        ContactError::Clearance => 2,
                        _ => 3,
                    }] += 1;
                    None
                }
            }
        })
        .collect();
    for (part, mut local, mut global, mut visibility) in &mut parts {
        let Some((grow, pivot, rotation)) = seats[part.index] else {
            *visibility = Visibility::Hidden;
            continue;
        };
        *local = Transform {
            translation: pivot + rotation * part.offset * grow,
            rotation,
            scale: part.scale * grow,
        };
        *global = GlobalTransform::from(*local);
        *visibility = Visibility::Visible;
    }
    stats.compact = patch.distance > 30.;
    stats.fallbacks.clear();
    if !patch.scales && patch.visible {
        for (i, &c) in patch.records.iter().enumerate() {
            if seats[i].is_some() || c.id.layer == BRUSH || patch.population.get(c.id).is_none() {
                continue;
            }
            let anchor = lod
                .ground()
                .and_then(|g| g.terrain_point(c.direction, eye))
                .unwrap_or(patch.anchors[i]);
            if (eye - anchor).dot(anchor) > 0.
                && let Ok(p) = lens.world_to_viewport(camera, model.transform_point(anchor))
                && lens
                    .logical_viewport_rect()
                    .is_some_and(|rect| rect.contains(p))
            {
                stats.fallbacks.push((p, c.id.layer));
            }
        }
    }
    stats.counts = counts;
    stats.failed = failed;
}

#[derive(Component)]
struct Hud;
fn update_hud(
    demo: Option<Res<gameplay::Demo>>,
    stats: Res<ViewStats>,
    patch: Res<Patch>,
    mut hud: Single<&mut Text, With<Hud>>,
) {
    let ViewStats { counts, failed, .. } = *stats;
    let [trees, rocks, brush] = counts;
    let mut label = if patch.visible {
        format!("{trees} trees    {brush} brush    {rocks} rocks")
    } else {
        "Scattering hidden".into()
    };
    if patch.scales && patch.visible {
        label = "Tree heights    0.10    0.20    0.30    0.50     |     Unit    Building".into();
    }
    label += &format!(
        "     {}    {:.1} units",
        ["Day", "Dusk", "Night"][patch.light],
        patch.distance
    );
    if patch.debug && !patch.scales {
        let [water, slope, base, habitat, spacing, density] = patch.rejected;
        let [coast, steep, crown, support] = failed;
        label += &format!(
            "\n\nRejected during generation\nWater {water}    Slope {slope}    Support {base}\nHabitat {habitat}    Spacing {spacing}    Density {density}\n\nHidden in this view\nShore {coast}    Slope {steep}    Clearance {crown}    Base {support}"
        );
    }
    if patch.torch {
        label += "    Beam on";
    }
    label += "\nArrows  Orbit / zoom    L  Light    F  Beam    Space  Props    D  Details";
    if demo.is_some() {
        label += "    I  Target";
        label += &gameplay::label(demo);
    }
    if hud.0 != label {
        hud.0 = label;
    }
}

fn capture(
    mut commands: Commands,
    patch: Res<Patch>,
    mut state: Local<Capture>,
    time: Res<Time<Real>>,
    stats: Res<ViewStats>,
    lens: Single<&Camera, With<Camera3d>>,
    lod: Single<&TerrainLod>,
) {
    let ViewStats { counts, failed, .. } = *stats;
    let [trees, rocks, _] = counts;
    if let Some(path) = &patch.capture
        && (patch.sweep || (!lod.pending() && (patch.distance > 45. || lod.extra_vertices > 0)))
    {
        state.frames += 1;
        if state.frames > 90 && state.times.len() < patch.samples {
            state.times.push(time.delta_secs() * 1000.);
            if state.times.len() == patch.samples {
                state.times.sort_by(f32::total_cmp);
                println!(
                    "{} full frames, median {:.2} ms, p95 {:.2} ms, worst {:.2} ms",
                    patch.samples,
                    state.times[patch.samples / 2],
                    state.times[(patch.samples * 95).div_ceil(100) - 1],
                    state.times[patch.samples - 1]
                );
            }
        }
        let ready = 90 + patch.samples;
        // A cold renderer can still be compiling pipelines at the first readback.
        if state.frames >= ready && (state.frames - ready).is_multiple_of(90) {
            let last_attempt = state.frames >= ready + 450;
            if patch.scales && patch.visible {
                assert_eq!(trees + rocks, 6, "comparison anchors rejected: {failed:?}");
            }
            println!(
                "Viewport {:?}, seated {counts:?}, rejected {failed:?}, fallback symbols {}",
                lens.physical_viewport_size(),
                stats.fallbacks.len()
            );
            let path = path.clone();
            commands
                .spawn(
                    patch
                        .target
                        .clone()
                        .map_or_else(Screenshot::primary_window, Screenshot::image),
                )
                .observe(
                    move |shot: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                        let rgb = shot.image.clone().try_into_dynamic().unwrap().into_rgb8();
                        let data = rgb.as_raw();
                        let (lo, hi) = data
                            .iter()
                            .fold((255u8, 0u8), |(a, b), &v| (a.min(v), b.max(v)));
                        if hi - lo <= 16 {
                            assert!(!last_attempt, "renderer returned six blank frames");
                            return;
                        }
                        rgb.save(&path).unwrap();
                        exit.write(AppExit::Success);
                    },
                );
        }
    }
}
