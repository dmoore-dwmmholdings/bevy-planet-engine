//! Camera-local 2D renderer. There is no global planet, player or input resource.
use crate::{Landscape2d, World, material::Climate};
use bevy::{
    camera::{CameraUpdateSystems, visibility::RenderLayers},
    prelude::*,
    render::{render_resource::AsBindGroup, storage::ShaderBuffer},
    shader::ShaderRef,
    sprite_render::{Material2d, Material2dPlugin},
};

/// Renders a Landscape2d behind the host game's sprites on its Camera2d.
pub struct Landscape2dPlugin;
impl Plugin for Landscape2dPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "landscape.wesl");
        app.add_plugins(Material2dPlugin::<Scenery>::default())
            .add_systems(
                PostUpdate,
                (
                    (attach, fit)
                        .chain()
                        .after(CameraUpdateSystems)
                        .before(TransformSystems::Propagate),
                    refresh
                        .after(TransformSystems::Propagate)
                        .before(bevy::asset::AssetEventSystems),
                ),
            );
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
struct Scenery {
    #[uniform(0)]
    climate: Climate,
    #[uniform(1)]
    clock: Vec4,
    #[uniform(2)]
    weather: Vec4,
    #[uniform(3)]
    grid: Vec4,
    #[storage(4, read_only)]
    columns: Handle<ShaderBuffer>,
}

impl Material2d for Scenery {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_planet_engine/landscape.wesl".into()
    }
}

#[derive(Component)]
struct Backdrop {
    panel: Entity,
    material: Handle<Scenery>,
    cached: Option<Strip>,
}

struct Strip {
    first: i32,
    last: i32,
    world: World,
}

// Keep a margin for tree roots and another quarter screen before recycling.
fn strip(l: &Landscape2d, left: f32, right: f32, cached: &mut Option<Strip>) -> Option<Vec<Vec4>> {
    let start = ((left - 96.) / Landscape2d::STEP).floor() as i32;
    let end = ((right + 96.) / Landscape2d::STEP).ceil() as i32;
    if let Some(s) = cached
        && s.first <= start
        && s.last >= end
        && s.world.same_landscape(&l.world)
        && s.world.profile.temperature == l.world.profile.temperature
        && s.world.profile.moisture == l.world.profile.moisture
    {
        return None;
    }
    let pad = ((end - start) / 4).max(128);
    let first = start - pad;
    let last = end + pad;
    *cached = Some(Strip {
        first,
        last,
        world: l.world,
    });
    Some((first..=last).map(|i| l.column(i)).collect())
}

type NewCamera = (With<Camera2d>, Without<Backdrop>);

fn attach(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Scenery>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    cameras: Query<(Entity, &Landscape2d), NewCamera>,
) {
    for (camera, l) in &cameras {
        let material = materials.add(Scenery {
            climate: l.world.profile.into(),
            clock: Vec4::ZERO,
            weather: Vec4::ZERO,
            grid: Vec4::ZERO,
            columns: buffers.add(ShaderBuffer::from(vec![Vec4::ZERO; 2])),
        });
        let panel = commands
            .spawn((
                ChildOf(camera),
                Mesh2d(meshes.add(Rectangle::new(1., 1.))),
                MeshMaterial2d(material.clone()),
                RenderLayers::default(),
            ))
            .id();
        commands.entity(camera).insert(Backdrop {
            panel,
            material,
            cached: None,
        });
    }
}

type CameraState<'a> = (
    Entity,
    &'a Backdrop,
    Option<&'a Projection>,
    Option<&'a RenderLayers>,
    Has<Landscape2d>,
    Has<Camera2d>,
);

fn fit(
    mut commands: Commands,
    cameras: Query<CameraState>,
    mut panels: Query<(&mut Transform, &mut RenderLayers), Without<Backdrop>>,
) {
    for (entity, backdrop, projection, layers, landscape, camera) in &cameras {
        let Some(Projection::Orthographic(proj)) = projection.filter(|_| landscape && camera)
        else {
            commands.entity(backdrop.panel).try_despawn();
            commands.entity(entity).remove::<Backdrop>();
            continue;
        };
        if let Ok((mut transform, mut panel_layers)) = panels.get_mut(backdrop.panel) {
            let z = -(proj.far - 0.01 * (proj.far - proj.near));
            transform.set_if_neq(
                Transform::from_translation(proj.area.center().extend(z))
                    .with_scale(proj.area.size().extend(1.)),
            );
            panel_layers.set_if_neq(layers.cloned().unwrap_or_default());
        }
    }
}

fn refresh(
    time: Res<Time>,
    mut cameras: Query<(
        &GlobalTransform,
        &Projection,
        &mut Landscape2d,
        &mut Backdrop,
    )>,
    mut materials: ResMut<Assets<Scenery>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    for (transform, projection, mut l, mut backdrop) in &mut cameras {
        let Projection::Orthographic(proj) = projection else {
            continue;
        };
        if l.animate {
            l.seconds += time.delta_secs();
        }
        let center = transform.translation().truncate();
        let Some(mut m) = materials.get_mut(&backdrop.material) else {
            continue;
        };
        if let Some(columns) = strip(
            &l,
            center.x + proj.area.min.x,
            center.x + proj.area.max.x,
            &mut backdrop.cached,
        ) {
            let mut buffer = buffers.get_mut(&m.columns).unwrap();
            buffer.clear();
            buffer.extend_from_slice(&columns);
        }
        let first = backdrop.cached.as_ref().unwrap().first;
        m.grid = Vec4::new(
            center.x,
            center.y,
            first as f32 * Landscape2d::STEP,
            Landscape2d::STEP,
        );
        let world = l.world;
        m.climate = world.profile.into();
        m.clock = Vec4::new(
            l.seconds,
            l.daylight_phase(),
            crate::noise::unit(world.seed) * 1000.,
            world.profile.water.wind_m_s * world.profile.weather.wind.abs(),
        );
        m.weather = world.weather(l.seconds).state;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cache_survives_pan_and_replaces_changed_columns() {
        let mut l = Landscape2d::default();
        let mut cache = None;
        let columns = strip(&l, -600., 600., &mut cache).unwrap();
        let i = -cache.as_ref().unwrap().first as usize;
        assert_eq!(columns[i].x, l.sample(0.).height);
        l.world.profile.density = 0.;
        assert!(strip(&l, -500., 700., &mut cache).is_none());
        l.world.profile.temperature += 0.2;
        assert!(strip(&l, -500., 700., &mut cache).is_some());
        let next = strip(&l, 0., 1200., &mut cache).unwrap();
        assert_eq!(next[-cache.unwrap().first as usize].x, columns[i].x);
    }
}
