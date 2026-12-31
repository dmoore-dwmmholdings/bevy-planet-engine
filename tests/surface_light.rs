//! Run with `cargo test --test surface_light -- --ignored` on a GPU host.
use bevy::{
    camera::{MainPassResolutionOverride, RenderTarget, Viewport},
    color::ColorToComponents,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::ExtractedCamera,
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    winit::WinitPlugin,
};
use bevy_planet_engine::{
    CelestialBody, CloudQuality, PlanetPlugin, SkySettings, SurfaceLight, material::Surface,
};

#[derive(Resource)]
struct Capture(Image);

fn capture(app: &mut App, target: &Handle<Image>) -> Image {
    app.world_mut()
        .spawn(Screenshot::image(target.clone()))
        .observe(|shot: On<ScreenshotCaptured>, mut commands: Commands| {
            commands.insert_resource(Capture(shot.image.clone()));
        });
    for _ in 0..240 {
        app.update();
        if let Some(frame) = app.world_mut().remove_resource::<Capture>() {
            return frame.0;
        }
    }
    panic!("GPU screenshot timed out");
}

#[test]
#[ignore = "requires a GPU"]
fn offset_cursor_and_fast_cloud_shadows() {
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
            .disable::<WinitPlugin>(),
        PlanetPlugin,
    ))
    .insert_resource(SkySettings {
        light_direction: Vec3::NEG_Z,
        animate: false,
        clouds: false,
        ..default()
    });
    app.sub_app_mut(RenderApp).add_systems(
        Render,
        (|mut commands: Commands, cameras: Query<Entity, With<ExtractedCamera>>| {
            for camera in &cameras {
                commands
                    .entity(camera)
                    .insert(MainPassResolutionOverride(UVec2::new(200, 150)));
            }
        })
        .in_set(RenderSystems::PrepareViews),
    );
    app.finish();
    app.cleanup();
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            480,
            360,
            TextureFormat::Bgra8UnormSrgb,
            None,
        ));
    app.world_mut().spawn(CelestialBody::planet(42, 100., 1.));
    app.world_mut().spawn((
        Camera3d::default(),
        Camera {
            viewport: Some(Viewport {
                physical_position: UVec2::new(40, 24),
                physical_size: UVec2::new(400, 300),
                ..default()
            }),
            ..default()
        },
        RenderTarget::Image(target.clone().into()),
        Transform::from_xyz(0., 0., 130.),
        Msaa::Off,
    ));
    for _ in 0..60 {
        app.update();
    }
    let dark = capture(&mut app, &target);
    app.add_systems(Update, |mut beam: ResMut<SurfaceLight>| {
        beam.cursor = Some(Vec2::new(280., 164.));
    });
    let lit = capture(&mut app, &target);
    // No upscaler is installed. Inspect the raw main pass at (40,24) +
    // ((280,164) - (40,24)) / 2. Its screen radius is 15 pass pixels.
    let rgb = |img: &Image, x, y| img.get_color_at(x, y).unwrap().to_linear().to_vec3();
    let gain = |x, y| (rgb(&lit, x, y) - rgb(&dark, x, y)).max_element();
    assert!(gain(160, 94) > 0.01, "missing beam at projected cursor");
    assert!(gain(167, 94) > 0.01, "beam too small");
    assert!(gain(179, 94).abs() < 0.005, "beam exceeds viewport radius");

    // Keep the same GPU context. Isolate ground shadows by skipping view
    // integration while retaining the forecast's cloud heights and density.
    #[derive(Resource)]
    struct Deck(Vec3);
    app.insert_resource(CloudQuality::Fast)
        .insert_resource(SkySettings {
            light_direction: Vec3::Z,
            animate: false,
            clouds: true,
            ..default()
        })
        .add_systems(
            Last,
            |deck: Res<Deck>, mut materials: ResMut<Assets<Surface>>| {
                for (_, surface) in materials.iter_mut() {
                    surface.forecast.air.x = 0.;
                    surface.forecast.state.w = 2.;
                    surface.forecast.layers = deck.0.extend(surface.forecast.layers.w);
                }
            },
        );
    let mut render_deck = |layer| {
        app.insert_resource(Deck(layer));
        for _ in 0..4 {
            app.update();
        }
        capture(&mut app, &target)
    };
    let clear = render_deck(Vec3::ZERO);
    for layer in [Vec3::Y, Vec3::Z] {
        let cloudy = render_deck(layer);
        // Test near the subsolar point where uniformly spaced taps missed
        // the upper layers. Reject isolated differences from pixel noise.
        let mut shaded = 0;
        for y in 75..123 {
            for x in 116..164 {
                if (rgb(&clear, x, y) - rgb(&cloudy, x, y)).max_element() > 0.01 {
                    shaded += 1;
                }
            }
        }
        assert!(shaded > 20, "{layer} shaded only {shaded} pixels");
    }
}
