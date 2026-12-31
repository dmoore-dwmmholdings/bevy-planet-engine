//! Create a body, position its orbit on the XZ plane, then hand it to gravity.
#[path = "../../common.rs"]
mod common;
#[path = "../../editor.rs"]
mod editor;
#[cfg(test)]
mod tests;
mod ui;
use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
};
use bevy_planet_engine::{
    Body, BodyKind, CelestialBody, Gravity, GravityMember, GravityPlugin, Preset, Star,
    SurfaceSampler, Velocity, World,
};
use common::Playback;
use std::f32::consts::TAU;

const SOLAR_MASS: f32 = 120.0;
const MIN_ORBIT: f32 = 2.6;
const MAX_ORBIT: f32 = 10.0;
const TEMPERATURES: [f32; 4] = [5772.0, 7800.0, 11000.0, 3100.0];

fn main() -> AppExit {
    common::demo("Bevy Planet Engine  /  Orbit workshop", |_| false)
        .add_plugins(GravityPlugin)
        .init_resource::<Workshop>()
        .init_resource::<Actions>()
        .add_systems(Startup, (stage, ui::panel, editor::setup))
        .add_systems(
            Update,
            (
                ui::input,
                pick_orbit,
                editor::update::<Workshop>,
                apply_actions,
                change_sun,
                update_scene,
                guides,
                ui::labels,
            )
                .chain(),
        )
        .run()
}

#[derive(Component)]
struct Draft;
#[derive(Component)]
struct InSystem;
#[derive(Component)]
struct Primary;

#[derive(Resource)]
struct Workshop {
    world: World,
    rocky: bool,
    radius: f32,
    orbit: f32,
    angle: f32,
    inspect: bool,
    editor: bool,
    seconds: f32,
    clearance: f32,
    yaw: f32,
    pitch: f32,
    pending: bool,
    speed: f32,
    zoom: f32,
    placed: Vec<Entity>,
    note: String,
    star_index: usize,
}

impl Default for Workshop {
    fn default() -> Self {
        Self {
            world: World::default(),
            rocky: false,
            radius: 0.66,
            orbit: 6.0,
            angle: 3.56,
            inspect: false,
            editor: false,
            seconds: 0.,
            clearance: 2.7,
            yaw: 0.,
            pitch: 0.,
            pending: true,
            speed: 1.0,
            zoom: 1.0,
            placed: Vec::new(),
            note: String::new(),
            star_index: 0,
        }
    }
}

impl editor::Editable for Workshop {
    fn seconds(&self) -> f32 {
        self.seconds
    }
    fn world(&self) -> World {
        self.world
    }
    fn showing(&self) -> bool {
        self.editor
    }
    fn toggle(&mut self) {
        self.editor = !self.editor;
    }
    fn apply(&mut self, w: World) {
        self.world = w;
        self.rocky = false;
        self.pending = true;
        self.note.clear();
    }
}
impl Workshop {
    fn body(&self) -> CelestialBody {
        let kind = if self.rocky {
            BodyKind::Moon(self.world)
        } else {
            BodyKind::Planet(self.world)
        };
        CelestialBody::new(kind, self.radius, self.radius.powi(3) * 0.25).with_resolution(82)
    }
    fn position(&self) -> Vec3 {
        Vec3::new(self.angle.cos(), 0.0, self.angle.sin()) * self.orbit
    }
    fn allowed(&self, others: impl Iterator<Item = (f32, f32)>) -> bool {
        others
            .into_iter()
            .all(|(orbit, radius)| (orbit - self.orbit).abs() > radius + self.radius + 0.18)
    }
}
#[derive(Component, Clone, Copy, PartialEq)]
enum Action {
    Seed(i32),
    Terrain,
    Editor,
    Sea(i32),
    Size(i32),
    Distance(i32),
    Angle(i32),
    Inspect,
    Launch,
    Undo,
    Pause,
    Rate(i32),
    Sun,
}

#[derive(Resource, Default)]
struct Actions(Vec<Action>);

fn launch(commands: &mut Commands, body: CelestialBody, pos: Vec3, g: &Gravity) -> Entity {
    let tangent = pos.cross(Vec3::Y).normalize();
    let speed = g.circular_speed(SOLAR_MASS, pos.length());
    commands
        .spawn((
            body,
            Transform::from_translation(pos),
            Velocity(tangent * speed),
            GravityMember,
            InSystem,
        ))
        .id()
}

fn stage(
    mut commands: Commands,
    mut w: ResMut<Workshop>,
    mut gravity: ResMut<Gravity>,
    play: Res<Playback>,
) {
    w.editor = play.editor;
    w.inspect = play.editor;
    gravity.time_scale = if play.paused { 0.0 } else { w.speed };
    commands.spawn((
        CelestialBody::sun(14, 1.22, SOLAR_MASS),
        Primary,
        GravityMember,
        InSystem,
    ));
    for (body, position) in [
        (
            CelestialBody::moon(75, 0.39, 0.02),
            Vec3::new(2.2, 0.0, -2.5),
        ),
        (
            CelestialBody::new(BodyKind::Planet(Preset::Lagoon.world(2048)), 0.76, 0.10),
            Vec3::new(7.8, 0.0, 3.8),
        ),
    ] {
        w.placed
            .push(launch(&mut commands, body, position, &gravity));
    }
    commands.spawn((Draft, w.body(), Transform::from_translation(w.position())));
}

fn pick_orbit(
    mut w: ResMut<Workshop>,
    window: Single<&Window>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
) {
    if w.editor && editor::over_panel(&window) {
        return;
    }
    if w.inspect {
        let sensitivity = match scroll.unit {
            MouseScrollUnit::Line => 0.16,
            MouseScrollUnit::Pixel => 0.002,
        };
        w.clearance = (w.clearance * (-scroll.delta.y * sensitivity).exp()).clamp(0.009, 4.);
        if mouse.pressed(MouseButton::Left)
            && window
                .cursor_position()
                .is_some_and(|p| p.x > ui::PANEL_WIDTH)
        {
            let scale = 0.005 * w.clearance.min(1.);
            w.yaw += motion.delta.x * scale;
            w.pitch = (w.pitch + motion.delta.y * scale).clamp(-1.54, 1.54);
        }
        return;
    }
    w.zoom = (w.zoom * (-scroll.delta.y * 0.06).exp()).clamp(0.5, 1.7);
    if mouse.pressed(MouseButton::Left)
        && let Some(cursor) = window.cursor_position()
        && cursor.x > ui::PANEL_WIDTH
        && let Ok(ray) = camera.0.viewport_to_world(camera.1, cursor)
        && let Some(p) = ray.plane_intersection_point(Vec3::ZERO, InfinitePlane3d::new(Dir3::Y))
    {
        w.orbit = p.length().clamp(MIN_ORBIT, MAX_ORBIT);
        w.angle = p.z.atan2(p.x);
        w.pending = true;
        w.note.clear();
    }
}

fn apply_actions(
    mut commands: Commands,
    mut actions: ResMut<Actions>,
    mut w: ResMut<Workshop>,
    mut gravity: ResMut<Gravity>,
    mut play: ResMut<Playback>,
    placed: Query<(&CelestialBody, &Transform), With<Velocity>>,
) {
    w.seconds = play.time;
    for action in actions.0.drain(..) {
        w.note.clear();
        match action {
            Action::Editor => {
                w.editor = !w.editor;
                continue;
            }
            Action::Sun => {
                w.star_index = (w.star_index + 1) % TEMPERATURES.len();
                continue;
            }
            Action::Seed(d) => w.world.seed = w.world.seed.wrapping_add_signed(d),
            Action::Terrain => w.rocky = !w.rocky,
            Action::Sea(d) => {
                if w.rocky {
                    w.world.impacts = w.world.impacts.saturating_add_signed(d * 200).min(5000)
                } else {
                    w.world.sea_level = (w.world.sea_level + d as f32 * 0.002).clamp(-0.02, 0.02)
                }
            }
            Action::Size(d) => w.radius = (w.radius + d as f32 * 0.05).clamp(0.2, 0.95),
            Action::Distance(d) => {
                w.orbit = (w.orbit + d as f32 * 0.25).clamp(MIN_ORBIT, MAX_ORBIT)
            }
            Action::Angle(d) => w.angle = (w.angle + d as f32 * TAU / 36.0).rem_euclid(TAU),
            Action::Inspect => w.inspect = !w.inspect,
            Action::Pause => {
                play.paused = !play.paused;
                continue;
            }
            Action::Rate(d) => {
                w.speed = (w.speed * 2.0_f32.powi(d)).clamp(0.125, 8.0);
                continue;
            }
            Action::Undo => {
                if let Some(id) = w.placed.pop() {
                    commands.entity(id).despawn();
                }
                continue;
            }
            Action::Launch => {
                if !w.allowed(
                    placed
                        .iter()
                        .map(|(b, t)| (t.translation.length(), b.radius)),
                ) {
                    w.note = "Move to a wider gap between orbits.".into();
                    continue;
                }
                let id = launch(&mut commands, w.body(), w.position(), &gravity);
                w.placed.push(id);
                w.note = format!("Seed {} is in orbit.", w.world.seed);
                w.pending = false;
                w.inspect = false;
                w.world.seed = w.world.seed.wrapping_add(1);
                break;
            }
        }
        w.pending = true;
    }
    gravity.time_scale = if play.paused { 0.0 } else { w.speed };
}

fn change_sun(w: Res<Workshop>, mut primary: Single<&mut CelestialBody, With<Primary>>) {
    let kind = BodyKind::Sun(Star {
        seed: 14 + w.star_index as u32,
        kelvin: TEMPERATURES[w.star_index],
        ..default()
    });
    if primary.kind != kind {
        primary.kind = kind;
    }
}

type DraftQuery<'w, 's> = Single<
    'w,
    's,
    (
        &'static mut CelestialBody,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    (With<Draft>, Without<Camera3d>),
>;

fn update_scene(
    w: Res<Workshop>,
    play: Res<Playback>,
    window: Single<&Window>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut draft: DraftQuery,
    mut cache: Local<Option<(World, Body, SurfaceSampler)>>,
    mut system: Query<&mut Visibility, (With<InSystem>, Without<Draft>)>,
) {
    let (body, transform, vis) = &mut *draft;
    if **body != w.body() {
        **body = w.body();
    }
    **vis = if w.pending {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for mut v in &mut system {
        *v = if w.inspect {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
    }
    transform.rotation = if w.inspect {
        Quat::from_euler(EulerRot::XYZ, w.pitch, w.yaw, 0.)
    } else {
        Quat::from_rotation_y(play.time * 0.18)
    };
    let aspect = window.width() / window.height().max(1.0);
    let panel_fraction = if w.editor {
        0.
    } else {
        (ui::PANEL_WIDTH / window.width()).min(0.55)
    };
    let scale = (1.16 / (aspect * (1.0 - panel_fraction))).max(1.0);
    let (focus, dir, distance) = if w.inspect {
        transform.translation = Vec3::new(5.0, -2.4, -4.0);
        let kind = if w.rocky { Body::Moon } else { Body::Planet };
        if cache
            .as_ref()
            .is_none_or(|(world, b, _)| *world != w.world || *b != kind)
        {
            *cache = Some((w.world, kind, w.world.sampler(kind)));
        }
        let dir = Dir3::new(transform.rotation.inverse() * Vec3::Z).unwrap();
        let surface = cache.as_ref().unwrap().2.radius(dir);
        (
            transform.translation,
            Vec3::Z,
            (surface + w.clearance * scale) * w.radius,
        )
    } else {
        transform.translation = w.position();
        (
            Vec3::ZERO,
            Vec3::new(0.0, 0.85, 0.53).normalize(),
            29.0 * w.zoom * scale,
        )
    };
    let shift = if w.inspect {
        (w.clearance / 2.7).min(1.)
    } else {
        1.
    };
    let target = focus - Vec3::X * distance * 0.384 * aspect * panel_fraction * shift;
    **camera = Transform::from_translation(target + dir * distance).looking_at(target, Vec3::Y);
}

fn guides(
    mut gizmos: Gizmos,
    w: Res<Workshop>,
    placed: Query<(&CelestialBody, &Transform), With<Velocity>>,
) {
    if w.inspect {
        return;
    }
    let plane = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    for (_, t) in &placed {
        gizmos
            .circle(plane, t.translation.length(), Color::srgb(0.17, 0.26, 0.34))
            .resolution(192);
    }
    if w.pending {
        let valid = w.allowed(
            placed
                .iter()
                .map(|(b, t)| (t.translation.length(), b.radius)),
        );
        let color = if valid {
            ui::MINT
        } else {
            Color::srgb(1.0, 0.31, 0.2)
        };
        gizmos.circle(plane, w.orbit, color).resolution(192);
        gizmos
            .circle(Isometry3d::new(w.position(), plane), w.radius + 0.19, color)
            .resolution(72);
    }
}
