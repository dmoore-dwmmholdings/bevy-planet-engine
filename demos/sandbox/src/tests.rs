use super::*;

fn sandbox() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, GravityPlugin))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_secs_f64(1.0 / 64.0),
        ))
        .init_resource::<Workshop>()
        .init_resource::<Playback>()
        .init_resource::<Actions>()
        .add_systems(Startup, stage)
        .add_systems(Update, (apply_actions, change_sun).chain());
    app.update();
    app
}
fn act(app: &mut App, actions: &[Action]) {
    app.world_mut()
        .resource_mut::<Actions>()
        .0
        .extend_from_slice(actions);
    app.update();
}

#[test]
fn inspect_place_reject_overlap_then_undo() {
    let mut app = sandbox();
    act(
        &mut app,
        &[
            Action::Inspect,
            Action::Seed(1),
            Action::Terrain,
            Action::Size(-1),
        ],
    );
    let draft = app
        .world_mut()
        .query_filtered::<Entity, With<Draft>>()
        .single(app.world())
        .unwrap();
    assert!(app.world().get::<GravityMember>(draft).is_none());
    let w = app.world().resource::<Workshop>();
    assert!(w.inspect);
    let expected = w.body();
    assert!(matches!(
        expected.kind,
        BodyKind::Moon(World { seed: 43, .. })
    ));
    act(&mut app, &[Action::Launch]);
    let w = app.world().resource::<Workshop>();
    assert_eq!(w.placed.len(), 3);
    assert!(!w.pending && !w.inspect);
    let id = w.placed[2];
    let world = app.world();
    assert_eq!(world.get::<CelestialBody>(id), Some(&expected));
    let p = world.get::<Transform>(id).unwrap().translation;
    let v = world.get::<Velocity>(id).unwrap().0;
    assert!(p.dot(v).abs() < 1e-5);
    assert!(
        (v.length()
            - world
                .resource::<Gravity>()
                .circular_speed(SOLAR_MASS, p.length()))
        .abs()
            < 1e-4
    );
    app.update();
    assert!(
        app.world()
            .get::<Transform>(id)
            .unwrap()
            .translation
            .distance(p)
            > 0.0
    );
    act(&mut app, &[Action::Angle(2), Action::Launch]);
    assert_eq!(app.world().resource::<Workshop>().placed.len(), 3);
    act(&mut app, &[Action::Undo]);
    assert!(app.world().get_entity(id).is_err());
    assert_eq!(app.world().resource::<Workshop>().placed.len(), 2);
}

#[test]
fn stellar_preset_does_not_change_gravity_and_pause_stops_motion() {
    let mut app = sandbox();
    act(&mut app, &[Action::Sun, Action::Pause]);
    let primary = app
        .world_mut()
        .query_filtered::<&CelestialBody, With<Primary>>()
        .single(app.world())
        .unwrap();
    assert_eq!(primary.mass, SOLAR_MASS);
    assert!(matches!(primary.kind,BodyKind::Sun(s) if s.kelvin==7800.0));
    assert_eq!(app.world().resource::<Gravity>().time_scale, 0.0);
    let id = app.world().resource::<Workshop>().placed[0];
    let before = app.world().get::<Transform>(id).unwrap().translation;
    app.update();
    assert_eq!(
        before,
        app.world().get::<Transform>(id).unwrap().translation
    );
    act(&mut app, &[Action::Pause, Action::Rate(1)]);
    assert_eq!(app.world().resource::<Gravity>().time_scale, 2.0);
}

#[test]
fn planet_preserves_custom_biomes_at_launch() {
    use editor::{Choice, Editable, Setting};
    let mut app = sandbox();
    let mut workshop = app.world_mut().resource_mut::<Workshop>();
    let mut world = workshop.world;
    let mut lod = bevy_planet_engine::LodSettings::default();
    for choice in [
        Choice::Load(Preset::Fungal),
        Choice::Adjust(Setting::Terrain, 1),
        Choice::Adjust(Setting::Moisture, -1),
        Choice::Sky(0x39ffd3),
        Choice::Adjust(Setting::Wind, -1),
        Choice::Adjust(Setting::Storms, 1),
        Choice::Adjust(Setting::Speed, 1),
        Choice::Adjust(Setting::Tides, 1),
        Choice::Adjust(Setting::Radius, 1),
        Choice::Adjust(Setting::WaveWind, 1),
        Choice::Adjust(Setting::Levels, -1),
    ] {
        choice.change(&mut world, &mut lod, 5.);
    }
    assert_eq!(world.seed, 42);
    assert_eq!(world.profile.terrain, bevy_planet_engine::Terrain::Islands);
    assert_eq!(world.profile.palette, Preset::Fungal);
    assert_eq!(world.profile.sky, 0x39ffd3);
    assert_eq!(lod.levels, 7);
    assert_eq!(world.profile.weather.wind, 0.75);
    assert_eq!(world.profile.weather.speed, 1.25);
    assert_eq!(world.profile.water.tides, 1.5);
    assert_eq!(world.profile.water.wind_m_s, 12.);
    assert_eq!(world.profile.physics.radius_m, 250_000.);
    workshop.apply(world);
    act(&mut app, &[Action::Launch]);
    let id = app.world().resource::<Workshop>().placed[2];
    app.world_mut()
        .resource_mut::<Workshop>()
        .apply(Preset::Frozen.world(99));
    app.update();
    assert_eq!(
        app.world().get::<CelestialBody>(id).unwrap().kind,
        BodyKind::Planet(world)
    );
}
