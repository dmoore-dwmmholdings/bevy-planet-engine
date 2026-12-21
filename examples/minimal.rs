//! A game supplies its own camera and can attach physics to either root.
use bevy::prelude::*;
use bevy_planet_engine::{CelestialBody, PlanetPlugin, Starfield};

fn main() {
    App::new()
        .add_plugins((DefaultPlugins, PlanetPlugin))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Starfield);
            commands.spawn(CelestialBody::planet(42, 1.0, 1.0));
            commands.spawn((
                CelestialBody::sun(7, 0.6, 500.0),
                Transform::from_xyz(-2.2, 0.6, 0.5),
            ));
            commands.spawn((Camera3d::default(), Transform::from_xyz(-0.8, 0.1, 4.0)));
        })
        .run();
}
