//! Run with cargo test --test terrain_prepass -- --ignored --nocapture
use bevy::{
    camera::RenderTarget,
    core_pipeline::prepass::{DepthPrepass, NormalPrepass},
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use bevy_planet_engine::{CelestialBody, PlanetPlugin, Rivers, SkySettings, TerrainLod};

#[derive(Resource)]
struct Frame(Image);

fn capture(app: &mut App, target: &Handle<Image>) -> Vec<u8> {
    app.world_mut()
        .spawn(Screenshot::image(target.clone()))
        .observe(|event: On<ScreenshotCaptured>, mut commands: Commands| {
            commands.insert_resource(Frame(event.image.clone()));
        });
    for _ in 0..240 {
        app.update();
        if let Some(frame) = app.world_mut().remove_resource::<Frame>() {
            return frame.0.try_into_dynamic().unwrap().into_rgb8().into_raw();
        }
    }
    panic!("Timed out reading the render target")
}

#[test]
#[ignore = "requires a GPU"]
fn depth_and_secondary_views_match_displaced_surface() {
    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins
            .set(bevy::render::RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>(),
        PlanetPlugin,
    ));
    let world = bevy_planet_engine::World::default();
    let bake = world.bake_planet(96);
    let pool = &bake.sampler().lakes()[0];
    let dir = *pool.center;
    let eye = dir * (1. + pool.level + 0.024) * 100.;
    app.insert_resource(SkySettings {
        clouds: false,
        animate: false,
        light_direction: dir,
        ..default()
    });
    app.finish();
    app.cleanup();
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            512,
            384,
            TextureFormat::Bgra8UnormSrgb,
            None,
        ));
    app.world_mut().spawn((
        CelestialBody::planet(42, 100., 1.).with_resolution(96),
        bake,
    ));
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            RenderTarget::from(target.clone()),
            Transform::from_translation(eye).looking_at(Vec3::ZERO, dir.any_orthonormal_vector()),
            Msaa::Off,
        ))
        .id();
    settle(&mut app);
    for _ in 0..10 {
        app.update();
    }
    let reference = capture(&mut app, &target);
    assert!(reference.iter().max().unwrap() - reference.iter().min().unwrap() > 20);
    for normals in [false, true] {
        app.world_mut().entity_mut(camera).insert(DepthPrepass);
        if normals {
            app.world_mut().entity_mut(camera).insert(NormalPrepass);
        }
        for _ in 0..6 {
            app.update();
        }
        let pixels = capture(&mut app, &target);
        let changed = changed_pixels(&reference, &pixels);
        eprintln!("normal prepass {normals}, pixels differing by >5: {changed}");
        assert!(
            changed < 512 * 384 / 1000,
            "prepass occluded the displaced surface"
        );
    }

    // The close camera is now a minimap. Refining the opposite hemisphere
    // must leave the visible water projected onto exactly the same base.
    app.world_mut()
        .entity_mut(camera)
        .insert(bevy_planet_engine::IgnoreTerrainLod);
    for _ in 0..6 {
        app.update();
    }
    let coarse = capture(&mut app, &target);
    assert!(changed_pixels(&reference, &coarse) > 100);
    let other = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            128,
            128,
            TextureFormat::Bgra8UnormSrgb,
            None,
        ));
    app.world_mut().spawn((
        Camera3d::default(),
        RenderTarget::from(other),
        Transform::from_translation(-eye).looking_at(Vec3::ZERO, dir.any_orthonormal_vector()),
        Msaa::Off,
    ));
    settle(&mut app);
    for _ in 0..6 {
        app.update();
    }
    let pixels = capture(&mut app, &target);
    let changed = changed_pixels(&coarse, &pixels);
    eprintln!("secondary camera pixels differing by >5: {changed}");
    assert!(
        changed < 512 * 384 / 1000,
        "distant patch affected the minimap"
    );
}

fn changed_pixels(reference: &[u8], pixels: &[u8]) -> usize {
    reference
        .as_chunks::<3>()
        .0
        .iter()
        .zip(pixels.as_chunks::<3>().0.iter())
        .filter(|(a, b)| a.iter().zip(*b).any(|(&x, &y)| x.abs_diff(y) > 5))
        .count()
}

fn settle(app: &mut App) {
    let start = std::time::Instant::now();
    loop {
        app.update();
        let world = app.world_mut();
        if world
            .query::<(&TerrainLod, &Rivers)>()
            .iter(world)
            .any(|(lod, r)| lod.extra_vertices > 0 && !lod.pending() && !r.pending())
        {
            break;
        }
        assert!(start.elapsed().as_secs() < 60, "refinement did not settle");
    }
}
