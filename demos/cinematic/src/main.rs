//! A 130-second, seekable tour. All stage distances are in planet radii.
mod air;
mod benchmark;
#[path = "../../common.rs"]
mod common;
mod convoy;
mod crossing;
mod playback;
use bevy::prelude::*;
use bevy_planet_engine::{BodyKind, CelestialBody, Preset, World as Planet};
use common::Playback;

const MOON: Vec3 = Vec3::new(-18., -2., -11.);
const LUNAR_RADIUS: f32 = 0.273;
const SUN: Vec3 = Vec3::new(-90., 15., 42.);
const SOLAR_RADIUS: f32 = 4.6;
const ALIEN: Vec3 = Vec3::new(51., -9., -34.);
const SPIN: f32 = 0.012;
const SHOTS: u32 = 13;
const SECONDS: f32 = 10.;

#[derive(Component)]
struct Spin(f32);

fn main() -> AppExit {
    let mut quality = None;
    let mut convoy = false;
    let mut app = common::demo("Bevy Planet Engine  /  Cinematic", |arg| {
        match arg {
            "--convoy" => convoy = true,
            "--native" => quality = Some(true),
            "--preview" => quality = Some(false),
            _ => return false,
        }
        true
    });
    let native = quality.unwrap_or(app.world().resource::<Playback>().capture.is_some());
    if convoy {
        return convoy::run(app, native);
    }
    playback::install(&mut app, native);
    if native {
        air::install(&mut app);
    }
    benchmark::install(&mut app);
    app.add_systems(Startup, (stage, crossing::stage))
        .add_systems(Update, (direct, crossing::animate).chain())
        .run()
}

fn stage(mut commands: Commands, mut play: ResMut<Playback>) {
    // A {shot} token requests one reproducible frame from each camera path.
    if let Some(pattern) = play.capture.clone().filter(|s| s.contains("{shot}")) {
        let offset = if play.time == 0. {
            0.5 * SECONDS
        } else {
            play.time.rem_euclid(SECONDS)
        };
        play.time = offset;
        play.capture = Some(pattern.replace("{shot}", "01"));
        play.queue = (1..SHOTS)
            .map(|i| {
                (
                    SECONDS * i as f32 + offset,
                    pattern.replace("{shot}", &format!("{:02}", i + 1)),
                )
            })
            .collect();
    }
    commands.spawn((
        CelestialBody::new(BodyKind::Planet(Preset::Fungal.world(42)), 1., 1.).with_resolution(176),
        Transform::from_translation(ALIEN),
        Spin(-0.008),
    ));
    commands.spawn((
        CelestialBody::planet(42, 1., 1.).with_resolution(220),
        Spin(SPIN),
    ));
    commands.spawn((
        CelestialBody::moon(42, LUNAR_RADIUS, 0.0123).with_resolution(220),
        Transform::from_translation(MOON),
        Spin(-0.014),
    ));
    commands.spawn((
        CelestialBody::sun(14, SOLAR_RADIUS, 500.),
        Transform::from_translation(SUN),
        Spin(0.026),
    ));
}

fn orbit(center: Vec3, radius: f32, az: f32, latitude: f32) -> Transform {
    let eye = center
        + radius
            * Vec3::new(
                az.sin() * latitude.cos(),
                latitude.sin(),
                az.cos() * latitude.cos(),
            );
    Transform::from_translation(eye).looking_at(center, Vec3::Y)
}

fn skim(center: Vec3, radius: f32, az: f32, latitude: f32, tilt: f32) -> Transform {
    let mut camera = orbit(center, radius, az, latitude);
    camera.rotate_local_x(tilt.to_radians());
    camera
}

// Follow the same pressure system through the whole pass, even when
// another storm becomes stronger. Evaluate the anchor at the shot midpoint.
fn storm_pass(t: f32, seconds: f32) -> Transform {
    let world = Planet::default();
    let local_sun = Quat::from_rotation_y(-SPIN * 75.) * SUN.normalize();
    let score = |s: Vec4| s.w * local_sun.dot(s.truncate()).max(0.);
    let (index, _) = world
        .weather(75.)
        .systems
        .into_iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| score(*a).total_cmp(&score(*b)))
        .unwrap();
    let axis =
        Quat::from_rotation_y(SPIN * seconds) * world.weather(seconds).systems[index].truncate();
    let track = axis.cross(Vec3::Y).normalize();
    let eye = axis * (1.56 - 0.19 * t) + track * (0.32 - 0.52 * t);
    Transform::from_translation(eye).looking_at(axis, Vec3::Y)
}

fn shot(index: u32, phase: f32) -> Transform {
    let seconds = (index as f32 + phase) * SECONDS;
    // Ease the cuts without stopping the camera completely.
    let t = phase * (0.44 + 0.56 * phase * (3. - 2. * phase));
    match index {
        // Daylight hemisphere.
        0 => orbit(
            Vec3::ZERO,
            3.94 - 0.61 * t,
            -0.81 + 0.41 * t,
            0.21 - 0.27 * t,
        ),
        // Traverse the limb above the highest ice clouds.
        1 => skim(
            Vec3::ZERO,
            Planet::default().atmosphere().outer_radius + 0.076 - 0.042 * t,
            -1.47 + 0.41 * t,
            -0.12,
            52. + 7. * t,
        ),
        // Track a coastline in body space below the lowest cloud base.
        2 => skim(
            Vec3::ZERO,
            1.012,
            -0.273 + 0.022 * t + SPIN * seconds,
            0.,
            81. + 5. * t,
        ),
        // Photosphere and corona.
        3 => orbit(
            SUN,
            SOLAR_RADIUS * (3.91 - 0.77 * t),
            -0.46 + 0.64 * t,
            0.07,
        ),
        // Craters along the lunar terminator.
        4 => orbit(
            MOON,
            LUNAR_RADIUS * (3.24 + 0.64 * t),
            -0.27 + 0.71 * t,
            0.1 - 0.24 * t,
        ),
        // Earth appears above the lunar horizon as the camera climbs.
        5 => {
            let az = (-MOON.x).atan2(-MOON.z) - 1.96 + 0.052 * t;
            let eye = orbit(MOON, LUNAR_RADIUS * (1.066 + 0.101 * t), az, 0.).translation;
            Transform::from_translation(eye).looking_at(Vec3::ZERO, (eye - MOON).normalize())
        }
        // The gap between fair-weather cumulus and the middle layer.
        6 => skim(
            Vec3::ZERO,
            1. + Planet::default().atmosphere().height_radii * (42.5 / 70.),
            -0.61 + 0.19 * t,
            -0.275,
            61. + 17. * t,
        ),
        7 => storm_pass(t, seconds),
        // A separate world under a different atmosphere.
        8 => orbit(ALIEN, 4.1 - 0.83 * t, -1.55 + 0.69 * t, 0.24 - 0.39 * t),
        9 => skim(
            ALIEN,
            Preset::Fungal.world(42).atmosphere().outer_radius + 0.065,
            -0.84 - 0.31 * t,
            -0.11,
            56. + 7. * t,
        ),
        // Sunrise across the dark limb.
        10 => {
            let ray = SUN.normalize();
            let side = Vec3::Y.cross(ray).normalize();
            let eye = -ray * 2.38 + side * (0.99 + 0.37 * t);
            Transform::from_translation(eye).looking_to(ray - side * 0.18, Vec3::Y)
        }
        12 => crossing::camera(phase),
        // Frame all three discs using perspective alone.
        _ => {
            let eye = Vec3::new(6.4 + 1.65 * t, 0.47 - 0.72 * t, -0.36 + 0.68 * t);
            Transform::from_translation(eye).looking_at(Vec3::ZERO, Vec3::Y)
        }
    }
}

fn direct(
    mut play: ResMut<Playback>,
    mut sky: ResMut<bevy_planet_engine::SkySettings>,
    keys: Res<ButtonInput<KeyCode>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut bodies: Query<(&Spin, &CelestialBody, &mut Transform, &mut Visibility), Without<Camera3d>>,
) {
    if keys.just_pressed(KeyCode::ArrowRight) {
        play.time = (play.time / SECONDS).floor() * SECONDS + SECONDS;
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        play.time = (play.time / SECONDS).floor() * SECONDS - SECONDS;
    }
    play.time = play.time.rem_euclid(SECONDS * SHOTS as f32);
    // Keep weather, geography and camera locked on a seek or loop boundary.
    sky.seconds = play.time;
    let s = play.time / SECONDS;
    let index = s as u32;
    **camera = shot(index, s.fract());
    for (spin, body, mut pose, mut visible) in &mut bodies {
        pose.rotation = Quat::from_rotation_y(spin.0 * play.time);
        let alien = matches!(body.kind,BodyKind::Planet(w) if w.profile.palette==Preset::Fungal);
        let hide = !matches!(body.kind, BodyKind::Sun(_))
            && (index == 12 || alien != matches!(index, 8 | 9));
        visible.set_if_neq(if hide {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_planet_engine::Body;
    #[test]
    fn paths_clear_displaced_terrain() {
        let world = Planet::default();
        let planet = world.sampler(Body::Planet);
        let moon = world.sampler(Body::Moon);
        let alien = Preset::Fungal.world(42).sampler(Body::Planet);
        for i in 0..SHOTS - 1 {
            for frame in 0..=120 {
                let t = frame as f32 / 120.;
                let now = (i as f32 + t) * SECONDS;
                let view = shot(i, t);
                assert!(view.rotation.is_finite());
                for (center, radius, rate, sampler) in [
                    (Vec3::ZERO, 1., SPIN, &planet),
                    (MOON, LUNAR_RADIUS, -0.014, &moon),
                    (ALIEN, 1., -0.008, &alien),
                ] {
                    let local =
                        Quat::from_rotation_y(-rate * now) * (view.translation - center) / radius;
                    let h = local.length() - sampler.radius(Dir3::new(local).unwrap());
                    assert!(h > 0.002, "shot {i} phase {t} clearance {h}");
                }
                assert!(view.translation.distance(SUN) > SOLAR_RADIUS * 1.55);
            }
        }
    }

    #[test]
    fn wide_frame_keeps_three_distinct_discs() {
        let half_height = 21f32.to_radians().tan();
        for frame in 0..=100 {
            let camera = shot(11, frame as f32 / 100.);
            let mut discs = Vec::new();
            for (center, radius) in [
                (Vec3::ZERO, Planet::default().atmosphere().outer_radius),
                (SUN, SOLAR_RADIUS * 1.55),
                (MOON, LUNAR_RADIUS * 1.15),
            ] {
                let p = camera.rotation.inverse() * (center - camera.translation);
                assert!(p.z < -radius);
                let xy = p.truncate() / (-p.z);
                let r = radius * (1. + xy.length_squared()).sqrt() / (-p.z - radius);
                assert!(xy.x.abs() + r < half_height * 1.6 && xy.y.abs() + r < half_height);
                for &(other, size) in &discs {
                    assert!(xy.distance(other) > size + r + 0.10);
                }
                discs.push((xy, r));
            }
        }
    }
}
