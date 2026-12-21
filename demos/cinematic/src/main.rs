//! Seven continuous camera moves in a looping tour.
#[path = "../../common.rs"]
mod common;
use bevy::prelude::*;
use bevy_planet_engine::{BodyKind, CelestialBody, Preset};
use common::Playback;

const MOON: Vec3 = Vec3::new(1.84, 0.42, -0.48);
const SUN: Vec3 = Vec3::new(-5.5, 1.6, 2.5);
const ALIEN: Vec3 = Vec3::new(24., 0., -21.);
const SHOTS: u32 = 7;
const SECONDS: f32 = 10.0;

#[derive(Component)]
struct Spin(f32);

fn main() -> AppExit {
    common::demo("Bevy Planet Engine  /  Cinematic")
        .add_systems(Startup, stage)
        .add_systems(Update, direct)
        .run()
}

fn stage(mut commands: Commands) {
    commands.spawn((
        CelestialBody::new(BodyKind::Planet(Preset::Fungal.world(42)), 1., 1.).with_resolution(176),
        Transform::from_translation(ALIEN),
        Spin(-0.008),
    ));
    commands.spawn((
        CelestialBody::planet(42, 1.0, 1.0).with_resolution(220),
        Spin(0.025),
    ));
    commands.spawn((
        CelestialBody::moon(42, 0.355, 0.01).with_resolution(220),
        Transform::from_translation(MOON),
        Spin(-0.014),
    ));
    commands.spawn((
        CelestialBody::sun(14, 1.05, 500.0),
        Transform::from_translation(SUN),
        Spin(0.026),
    ));
}

fn shot(index: u32, t: f32) -> Transform {
    let dolly =
        |center: Vec3, r: f32, az: f32, y: f32| center + Vec3::new(az.sin() * r, y, az.cos() * r);
    if index == 1 || index == 4 {
        let (center, radius, altitude, az, tilt) = if index == 1 {
            (Vec3::ZERO, 1.0, 0.11, -1.28 + 0.58 * t, 54.0_f32)
        } else {
            (MOON, 0.355, 0.09, -0.78 + 0.4 * t, 56.0_f32)
        };
        let eye = dolly(center, radius * (1.0 + altitude), az, 0.0);
        let mut camera = Transform::from_translation(eye).looking_at(center, Vec3::Y);
        camera.rotate_local_x(tilt.to_radians());
        return camera;
    }
    let (eye, aim) = match index {
        0 => (
            dolly(
                Vec3::X * 0.46,
                3.55 - 0.36 * t,
                -0.2 + 0.35 * t,
                0.18 - 0.2 * t,
            ),
            Vec3::X * 0.46,
        ),
        2 => (
            dolly(MOON, 0.78 + 0.46 * t, -1.05 + 0.86 * t, 0.17 - 0.19 * t),
            MOON,
        ),
        3 => (dolly(SUN, 3.62 - 0.85 * t, -0.46 + 0.64 * t, 0.24), SUN),
        5 => (
            dolly(ALIEN, 3.95 - 0.98 * t, -0.62 + 0.51 * t, 0.14 - 0.3 * t),
            ALIEN,
        ),
        _ => (
            dolly(Vec3::ZERO, 4.6 + 0.85 * t, 1.86 - 0.48 * t, -0.14),
            Vec3::new(-0.42, 0.17, 0.63),
        ),
    };
    Transform::from_translation(eye).looking_at(aim, Vec3::Y)
}
fn direct(
    mut play: ResMut<Playback>,
    keys: Res<ButtonInput<KeyCode>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut bodies: Query<(&Spin, &mut Transform), Without<Camera3d>>,
) {
    if keys.just_pressed(KeyCode::ArrowRight) {
        play.time = (play.time / SECONDS).floor() * SECONDS + SECONDS;
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        play.time = (play.time / SECONDS).floor() * SECONDS - SECONDS;
    }
    play.time = play.time.rem_euclid(SECONDS * SHOTS as f32);
    let s = play.time / SECONDS;
    **camera = shot(s as u32, s.fract());
    for (spin, mut body) in &mut bodies {
        body.rotation = Quat::from_rotation_y(spin.0 * play.time);
    }
}
