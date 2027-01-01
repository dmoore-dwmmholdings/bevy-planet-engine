//! A body-local, seekable replay. X is travel, Y is left and Z is up.
use super::common::Playback;
use bevy::prelude::*;
use bevy_planet_engine::{
    Body, BodyKind, CelestialBody, Deformation, Impact, Preset, PropPalette, SurfaceSampler,
    World as Planet,
};

const HIT: f32 = 1.8;
const SECOND_HIT: f32 = 8.45;
const UNIT: f32 = 0.0001;
const WIDTH: f32 = 1.04 * UNIT;
const GAUGE: f32 = 1.82 * UNIT;
const LARGE: Impact = Impact {
    center: Dir3::Z,
    radius: 0.00115,
    depth: 0.000365,
};

fn desert() -> Planet {
    let mut world = Preset::Desert.world(42);
    world.profile.water.runoff = 0.;
    world.profile.clouds = 0.;
    world.profile.roughness = 0.32;
    world.profile.relief = 0.28;
    world.sea_level = -0.005;
    world
}

fn direction(x: f32, y: f32) -> Dir3 {
    Dir3::new(Vec3::new(x, y, 1.)).unwrap()
}

fn small_hit() -> Impact {
    Impact {
        center: direction(0.00173, -0.00112),
        radius: 0.00023,
        depth: 0.,
    }
}

fn route(t: f32, side: f32) -> Dir3 {
    let x = (t - 5.55) * 0.00068;
    direction(x, 0.00032 * (x * 760.).sin() + side * GAUGE)
}

fn ground(base: &SurfaceSampler, layer: &Deformation, d: Dir3) -> Vec3 {
    *d * (1. + layer.site(base, d).elevation)
}

fn chassis(base: &SurfaceSampler, layer: &Deformation, t: f32) -> Transform {
    // Two support lines across the belts control pitch and roll. Seat on
    // the highest residual to bridge the crater lip with a rigid chassis.
    let points: [Vec3; 6] = std::array::from_fn(|i| {
        let dt = [-0.48, 0., 0.48][i / 2];
        ground(base, layer, route(t + dt, [-1., 1.][i % 2]))
    });
    let forward = (points[4] + points[5] - points[0] - points[1]).normalize();
    let left = points[3] - points[2];
    let up = forward.cross(left).normalize();
    let center = ground(base, layer, route(t, 0.));
    let clearance = points
        .iter()
        .map(|p| (*p - center).dot(up))
        .fold(0., f32::max);
    Transform {
        translation: center + up * (clearance - UNIT * 0.04),
        rotation: Quat::from_mat3(&Mat3::from_cols(forward, up.cross(forward), up)),
        scale: Vec3::splat(UNIT),
    }
}

pub(super) fn camera(phase: f32) -> Transform {
    let t = phase * 10.;
    static CENTER: std::sync::OnceLock<Vec3> = std::sync::OnceLock::new();
    let center = *CENTER.get_or_init(|| Vec3::Z * desert().sampler(Body::Planet).radius(Dir3::Z));
    let aim = center + Vec3::new((t - 5.) * 0.00022, 0., -0.00005);
    let angle = -0.75 + phase * 0.92;
    let height = 0.0031 + 0.0015 * (phase * std::f32::consts::PI).sin();
    let eye = aim + Vec3::new(angle.sin() * 0.0048, -angle.cos() * 0.0048, height);
    Transform::from_translation(eye).looking_at(aim, Vec3::Z)
}

#[derive(Component)]
pub(super) struct Stage {
    base: SurfaceSampler,
    last: Option<f32>,
    stroke: i32,
    travel: [f32; 2],
}
#[derive(Component)]
pub(super) enum Actor {
    Shadow(Handle<Mesh>),
    Crawler,
    Shell,
    Flash,
    Debris(u32),
    Dust(u32),
}

pub(super) fn stage(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<Assets<bevy_planet_engine::material::Surface>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
) {
    let world = desert();
    let palette = PropPalette::new(
        &materials,
        [
            Color::srgb_u8(39, 43, 45),
            Color::srgb_u8(81, 108, 115),
            Color::srgb_u8(232, 210, 166),
            Color::srgb_u8(239, 104, 33),
            Color::srgb_u8(132, 78, 49),
        ],
    );
    let root = commands
        .spawn((
            CelestialBody::new(BodyKind::Planet(world), 1., 1.).with_resolution(196),
            Stage {
                base: world.sampler(Body::Planet),
                last: None,
                stroke: 0,
                travel: [0.; 2],
            },
            Deformation::default(),
            Visibility::Hidden,
        ))
        .id();
    let crawler = commands
        .spawn((
            Actor::Crawler,
            ChildOf(root),
            Transform::default(),
            Visibility::Inherited,
        ))
        .id();
    // Merge rigid parts by finish. The palette shares the terrain's sun and haze.
    for (i, mesh) in vehicle().into_iter().enumerate() {
        commands.spawn((
            ChildOf(crawler),
            Mesh3d(meshes.add(mesh)),
            palette.material(i),
        ));
    }
    let shadow = meshes.add(shadow_mesh());
    commands.spawn((
        Actor::Shadow(shadow.clone()),
        ChildOf(root),
        Mesh3d(shadow),
        MeshMaterial3d(standard.add(StandardMaterial {
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            ..default()
        })),
        bevy::camera::visibility::NoFrustumCulling,
    ));
    let sphere = meshes.add(Sphere::new(1.).mesh().ico(1).unwrap());
    let hot = standard.add(StandardMaterial {
        unlit: true,
        base_color: Color::linear_rgb(14., 4.2, 0.55),
        alpha_mode: AlphaMode::Add,
        ..default()
    });
    for actor in [Actor::Shell, Actor::Flash] {
        commands.spawn((
            actor,
            ChildOf(root),
            Mesh3d(sphere.clone()),
            MeshMaterial3d(hot.clone()),
        ));
    }
    // A soft radial falloff on one shared camera-facing mesh.
    let mut dust = Plane3d::default()
        .mesh()
        .size(2., 2.)
        .subdivisions(10)
        .build()
        .rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
    let colors = dust
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .unwrap()
        .as_float3()
        .unwrap()
        .iter()
        .map(|&p| {
            [
                0.61,
                0.32,
                0.14,
                0.33 * (1. - Vec3::from(p).length_squared()).max(0.).powi(3),
            ]
        })
        .collect::<Vec<_>>();
    dust.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    let cloud = meshes.add(dust);
    let sand = standard.add(StandardMaterial {
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    for k in 0..24 {
        commands.spawn((
            Actor::Dust(k),
            ChildOf(root),
            Mesh3d(cloud.clone()),
            MeshMaterial3d(sand.clone()),
        ));
    }
    let rock = meshes.add(Sphere::new(1.).mesh().ico(0).unwrap());
    for k in 0..48 {
        commands.spawn((
            Actor::Debris(k),
            ChildOf(root),
            Mesh3d(rock.clone()),
            palette.material(4),
        ));
    }
    commands.entity(root).insert(palette);
}

// Project the soft contact shadow onto the same varying bed as the suspension.
// The mesh stays local to the vehicle, so its bounds also follow the replay.
const COLS: usize = 18;
const ROWS: usize = 10;

pub(super) fn shadow_mesh() -> Mesh {
    use bevy::{
        asset::RenderAssetUsages,
        mesh::{Indices, PrimitiveTopology},
    };
    let mut colors = vec![];
    let mut triangles = vec![];
    for y in 0..=ROWS {
        for x in 0..=COLS {
            let dx = (x as f32 - 8.5).abs();
            let dy = (y as f32 - 5.).abs();
            let alpha = ((8.4 - dx) * 0.52).clamp(0., 1.) * ((5. - dy) * 0.6).clamp(0., 1.);
            colors.push([0.024_f32, 0.012, 0.01, 0.72 * alpha]);
            if x < COLS && y < ROWS {
                let a = (y * (COLS + 1) + x) as u32;
                let b = a + COLS as u32 + 1;
                triangles.extend([a, a + 1, b, b, a + 1, b + 1]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0_f32; 3]; colors.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0_f32, 0., 1.]; colors.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(triangles))
}

fn shadow(
    base: &SurfaceSampler,
    layer: &Deformation,
    body: Transform,
    mesh: &mut Mesh,
) -> Transform {
    let center = body.translation;
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    else {
        unreachable!()
    };
    for (i, p) in positions.iter_mut().enumerate() {
        let x = (i % (COLS + 1)) as f32;
        let y = (i / (COLS + 1)) as f32;
        let local = Vec3::new((x - 8.5) * 0.84, (y - 5.) * 0.73, 0.);
        let projected = body.transform_point(local) + UNIT * Vec3::new(2.1, -0.4, 0.);
        let d = Dir3::new(projected).unwrap();
        *p = (ground(base, layer, d) + *d * 0.000008 - center).to_array();
    }
    Transform::from_translation(center)
}

pub(super) fn vehicle() -> [Mesh; 4] {
    let block =
        |p: [f32; 3], s: [f32; 3]| Mesh::from(Cuboid::from_size(s.into())).translated_by(p.into());
    let mut tracks = block([0., 0., 1.15], [6.6, 3.6, 0.82]);
    let mut hull = block([0., 0., 1.64], [7.7, 3.85, 1.1]);
    let mut panels = block([-0.4, 0., 2.3], [4.3, 2.85, 0.55]);
    let mut paint = block([2.75, 0., 2.21], [0.62, 3.87, 0.07]);
    for sign in [-1., 1.] {
        let y = sign * GAUGE / UNIT;
        tracks
            .merge(&block([0., y, 0.72], [7.55, 1.02, 1.38]))
            .unwrap();
        panels
            .merge(&block([0., y, 1.63], [7.9, 1.12, 0.37]))
            .unwrap();
        paint
            .merge(&block([2.75, y, 1.84], [0.62, 1.15, 0.08]))
            .unwrap();
        for x in [-3., -1.5, 0., 1.5, 3.] {
            let wheel = Mesh::from(Cylinder::new(0.56, 0.14)).translated_by(Vec3::new(
                x,
                y + sign * 0.5,
                0.73,
            ));
            hull.merge(&wheel).unwrap();
        }
        for i in 0..16 {
            tracks
                .merge(&block([i as f32 * 0.47 - 3.5, y, 0.16], [0.29, 1.11, 0.32]))
                .unwrap();
        }
    }
    hull.merge(&block([-0.24, 0., 2.94], [3.18, 2.55, 0.82]))
        .unwrap();
    panels
        .merge(
            &Mesh::from(Cylinder::new(0.68, 0.22))
                .rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2))
                .translated_by(Vec3::new(-0.73, 0.28, 3.43)),
        )
        .unwrap();
    tracks
        .merge(&block([3.45, 0., 2.98], [4.6, 0.36, 0.36]))
        .unwrap();
    hull.merge(&block([5.59, 0., 2.98], [1.09, 0.48, 0.49]))
        .unwrap();
    paint
        .merge(&block([0.79, 0., 3.38], [0.41, 2.56, 0.08]))
        .unwrap();
    tracks
        .merge(&block([-1.55, 1., 3.98], [0.07, 0.07, 1.82]))
        .unwrap();
    for i in 0..5 {
        tracks
            .merge(&block(
                [-3.55 + 0.22 * i as f32, 0., 2.22],
                [0.13, 2.38, 0.08],
            ))
            .unwrap();
    }
    [tracks, hull, panels, paint]
}

impl Stage {
    fn replay(&mut self, layer: &mut Deformation, t: f32) {
        // Rebuild from the start on a seek. Sample by distance/time, never by frame.
        if self.last.is_none_or(|last| last > t) {
            *layer = Deformation::default();
            self.stroke = -30;
            self.travel = [0.; 2];
            self.last = None;
        }
        for (time, hit) in [
            (
                0.,
                Impact {
                    center: direction(-0.00172, 0.00131),
                    radius: 0.00032,
                    depth: 0.,
                },
            ),
            (HIT, LARGE),
            (SECOND_HIT, small_hit()),
        ] {
            if t >= time && self.last.is_none_or(|last| last < time) {
                assert!(layer.impact(hit));
            }
        }
        while (self.stroke + 1) as f32 * 0.1 <= t {
            let start = self.stroke as f32 * 0.1;
            // Compress weather time at the end. Wind fills older prints
            // from the left while the new tracks on the right stay crisp.
            let dust = start >= 7.5;
            layer.weather(if dust { 0.4 } else { 0.1 }, |d| {
                if dust {
                    ((start - 8.) * 1.5 - d.x * 1200.).clamp(0., 1.)
                } else {
                    0.
                }
            });
            for (i, side) in [-1., 1.].into_iter().enumerate() {
                let a = route(start, side);
                let b = route(start + 0.1, side);
                assert!(layer.track(a, b, WIDTH, self.travel[i]));
                self.travel[i] += a.distance(*b);
            }
            self.stroke += 1;
        }
        self.last = Some(t);
    }
}

pub(super) fn animate(
    play: Res<Playback>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut stage: Single<(&mut Stage, &mut Deformation, &mut Visibility)>,
    mut actors: Query<(&Actor, &mut Transform, &mut Visibility), Without<Stage>>,
) {
    let (state, marks, visibility) = &mut *stage;
    let t = play.time - 120.;
    visibility.set_if_neq(if t >= 0. {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if t < 0. || state.last == Some(t) {
        return;
    }
    state.replay(marks, t);
    let (age, hit) = if t >= SECOND_HIT - 0.8 {
        (t - SECOND_HIT, small_hit())
    } else {
        (t - HIT, LARGE)
    };
    let scale = hit.radius / LARGE.radius;
    let strike = *hit.center * state.base.radius(hit.center);
    let vehicle = chassis(&state.base, marks, t);
    let facing = camera(t / 10.).rotation;
    let incoming = Vec3::new(-0.8, 0.3, -0.65).normalize();
    for (actor, mut pose, mut visible) in &mut actors {
        let show = match *actor {
            Actor::Shadow(ref mesh) => {
                *pose = shadow(
                    &state.base,
                    marks,
                    vehicle,
                    &mut meshes.get_mut(mesh).unwrap(),
                );
                true
            }
            Actor::Crawler => {
                *pose = vehicle;
                true
            }
            Actor::Shell => {
                pose.translation = strike + incoming * age * 0.008;
                pose.rotation = Quat::from_rotation_arc(Vec3::X, incoming);
                pose.scale = Vec3::new(2.8, 0.26, 0.26) * UNIT;
                (-0.75..0.).contains(&age)
            }
            Actor::Flash => {
                pose.translation = strike;
                pose.scale = Vec3::splat(0.00068 * scale * (1. - age / 0.18).max(0.));
                (0. ..0.18).contains(&age)
            }
            Actor::Dust(k) => {
                let a = k as f32 * 2.39996;
                let v = 0.7 + 0.3 * (a * 8.).cos();
                let life = (age / (1.5 * v)).clamp(0., 1.);
                let spread = scale.sqrt() * 0.0015 * v * (1. - (-4. * life).exp());
                pose.translation =
                    strike + spread * Vec3::new(a.cos() + life * 0.42, a.sin(), 0.18 + 0.7 * life);
                pose.rotation = facing;
                pose.scale = Vec3::splat(scale.sqrt() * 0.00125 * (1. - life) * v);
                age >= 0. && life < 1.
            }
            Actor::Debris(k) => {
                let a = k as f32 * 2.39996;
                let v = 0.8 + 0.4 * (a * 8.).cos();
                pose.translation = strike
                    + age
                        * scale.sqrt()
                        * Vec3::new(
                            a.cos() * v * 0.0017,
                            a.sin() * v * 0.0017,
                            (1.5 + v - age * 2.2) * 0.001,
                        );
                pose.scale = Vec3::new(0.42, 0.28, 0.58)
                    * UNIT
                    * scale.sqrt()
                    * v
                    * (1. - age * 0.82).max(0.);
                pose.rotation = Quat::from_rotation_y(a + age * 12.);
                (0. ..1.2).contains(&age)
                    && pose.translation.length()
                        > 1. + marks
                            .site(&state.base, Dir3::new(pose.translation).unwrap())
                            .elevation
            }
        };
        visible.set_if_neq(if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> Stage {
        Stage {
            base: desert().sampler(Body::Planet),
            last: None,
            stroke: 0,
            travel: [0.; 2],
        }
    }

    #[test]
    fn seek_and_loop_restore_the_crossing() {
        let mut state = stage();
        let mut layer = Deformation::default();
        state.replay(&mut layer, 1.);
        assert!(layer.impacts().is_empty());
        assert_eq!(layer.scars().len(), 1);
        state.replay(&mut layer, 5.55);
        assert_eq!(layer.impacts().len(), 1);
        let pose = chassis(&state.base, &layer, 5.55);
        let dry = chassis(&state.base, &Deformation::default(), 5.55);
        assert!(dry.translation.z - pose.translation.z > LARGE.depth * 0.6);
        let count = layer.track_count();
        state.replay(&mut layer, 9.8);
        assert_eq!(layer.impacts().len(), 1);
        assert_eq!(layer.scars().len(), 2);
        assert!(chassis(&state.base, &layer, 9.8).translation.z > pose.translation.z + 0.00015);
        state.replay(&mut layer, 1.);
        assert!(layer.impacts().is_empty());
        assert_eq!(layer.scars().len(), 1);
        state.replay(&mut layer, 5.55);
        assert_eq!(layer.track_count(), count);
        assert_eq!(chassis(&state.base, &layer, 5.55), pose);
    }

    #[test]
    fn camera_and_unit_clear_the_changed_ground() {
        let mut state = stage();
        let mut layer = Deformation::default();
        for frame in 0..=240 {
            let phase = frame as f32 / 240.;
            let t = 10. * phase;
            state.replay(&mut layer, t);
            let eye = camera(phase).translation;
            let d = Dir3::new(eye).unwrap();
            assert!(eye.length() > layer.site(&state.base, d).radius() + 0.002);
            let pose = chassis(&state.base, &layer, t);
            assert!(pose.rotation.is_finite());
            assert!((pose.rotation * Vec3::Z).z > 0.7);
            for dt in [-0.48, 0., 0.48] {
                for side in [-1., 1.] {
                    let p = ground(&state.base, &layer, route(t + dt, side));
                    assert!((p - pose.translation).dot(pose.rotation * Vec3::Z) <= UNIT * 0.045);
                }
            }
        }
    }
}
