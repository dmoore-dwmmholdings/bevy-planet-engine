use crate::{
    Body, BodyKind, CelestialBody,
    material::{Surface, atmosphere_mesh, rock_map},
};
use bevy::{camera::visibility::RenderLayers, prelude::*, transform::TransformSystems};

/// Renders planets, moons and stars in your Bevy scene.
///
/// Register this once after Bevy's default plugins. It includes
/// [`crate::TerrainLodPlugin`] and [`crate::RiverPlugin`]. Your app supplies
/// the camera and can add a [`Starfield`] or choose its own background.
///
/// Give each [`CelestialBody`] a positive, uniform scale. If you use
/// [`RenderLayers`], put them on the body itself. The plugin copies those
/// layers to the meshes it generates, leaving your own children alone.
///
/// The nearest sun lights the planet. If there are no suns, the renderer
/// uses [`SkySettings::light_direction`]. Use [`crate::PropPalette`] to share
/// the planetary lighting with opaque props. Standard materials need Bevy lights.
pub struct PlanetPlugin;

/// A starry backdrop on a sphere with a radius of 500 scene units.
/// Keep its center near the camera if you plan to travel farther than that.
#[derive(Component)]
#[require(Transform, Visibility)]
pub struct Starfield;

/// Cursor light shared by the planets rendered by [`PlanetPlugin`].
///
/// Update this resource in `Update`. All views use the same physical target
/// coordinates. Set the cursor to `None` when the pointer leaves the window.
///
/// ```
/// use bevy::{prelude::*, window::PrimaryWindow};
/// use bevy_planet_engine::SurfaceLight;
///
/// fn follow_cursor(window: Single<&Window, With<PrimaryWindow>>, mut light: ResMut<SurfaceLight>) {
///     light.cursor = window.physical_cursor_position();
/// }
/// ```
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct SurfaceLight {
    /// Physical pixels from the top left of the render target. Defaults to off.
    pub cursor: Option<Vec2>,
    /// Radius as a fraction of viewport height.
    pub screen_radius: f32,
    /// Maximum radius in planet radii, estimated from the local pixel footprint.
    pub max_ground_radius: f32,
    /// Intensity relative to direct sunlight. Daylight suppresses the beam.
    pub brightness: f32,
}

impl Default for SurfaceLight {
    fn default() -> Self {
        Self {
            cursor: None,
            screen_radius: 0.1,
            max_ground_radius: 0.15,
            brightness: 0.55,
        }
    }
}

/// Quality of cloud rendering when [`SkySettings::clouds`] is enabled.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudQuality {
    /// Volumetric clouds with self-shadowing.
    #[default]
    Full,
    /// Fewer samples and approximate lighting for orbital views. Thin layers
    /// can look grainy, especially at grazing angles.
    Fast,
}

/// Shared illumination fallback and clock used by spherical bodies.
#[derive(Resource)]
pub struct SkySettings {
    /// Used when there is no sun.
    pub light_direction: Vec3,
    /// Advance [`Self::seconds`] using Bevy's virtual time.
    pub animate: bool,
    /// Render cloud volumes and their shadows. CPU forecasts remain available.
    pub clouds: bool,
    /// Shared simulation time in seconds. Disable [`Self::animate`] when supplying your own clock.
    pub seconds: f32,
}
impl Default for SkySettings {
    fn default() -> Self {
        Self {
            light_direction: Vec3::new(-0.8, 0.48, 0.6).normalize(),
            animate: true,
            clouds: true,
            seconds: 0.0,
        }
    }
}

#[derive(Resource)]
struct Materials {
    detail: Handle<Image>,
    volume: Handle<Image>,
    empty: Handle<bevy::render::storage::ShaderBuffer>,
    sphere: Handle<Mesh>,
    shell: Handle<Mesh>,
}

#[derive(Component)]
pub(crate) struct Parts(Vec<Entity>, CelestialBody);

impl Plugin for PlanetPlugin {
    fn build(&self, app: &mut App) {
        crate::material::register_surface_shader(app);
        crate::presentation::register(app);
        app.add_plugins((
            MaterialPlugin::<Surface>::default(),
            crate::TerrainLodPlugin,
            crate::RiverPlugin,
        ))
        .init_resource::<SkySettings>()
        .init_resource::<SurfaceLight>()
        .init_resource::<CloudQuality>()
        .add_systems(PreStartup, prepare)
        .add_systems(
            Update,
            (remove_visuals, build_visuals, sync_layers, build_sky).chain(),
        )
        .add_systems(PostUpdate, illuminate.after(TransformSystems::Propagate));
    }
}

// Limit propagation to the generated meshes. Gameplay children belong to the host.
fn sync_layers(
    mut commands: Commands,
    roots: Query<(&Parts, Option<&RenderLayers>)>,
    meshes: Query<Option<&RenderLayers>, With<Mesh3d>>,
) {
    for (parts, desired) in &roots {
        for &child in &parts.0 {
            if let Ok(current) = meshes.get(child)
                && current != desired
            {
                match desired {
                    Some(layers) => {
                        commands.entity(child).insert(layers.clone());
                    }
                    None => {
                        commands.entity(child).remove::<RenderLayers>();
                    }
                }
            }
        }
    }
}
fn prepare(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<bevy::render::storage::ShaderBuffer>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    commands.insert_resource(Materials {
        detail: images.add(rock_map()),
        empty: buffers.add(bevy::render::storage::ShaderBuffer::from(vec![Vec4::ZERO])),
        volume: images.add(crate::material::cloud_map()),
        sphere: meshes.add(Sphere::new(1.0).mesh().ico(52).unwrap()),
        shell: meshes.add(atmosphere_mesh()),
    });
}
fn remove_visuals(
    mut removed: RemovedComponents<CelestialBody>,
    parts: Query<&Parts>,
    mut commands: Commands,
) {
    for entity in removed.read() {
        if let Ok(parts) = parts.get(entity) {
            for &id in &parts.0 {
                commands.entity(id).try_despawn();
            }
            commands.entity(entity).remove::<Parts>();
        }
    }
}

fn surface(shared: &Materials, layer: f32) -> Surface {
    Surface {
        center_radius: Vec4::W,
        sun_layer: Vec3::Y.extend(layer),
        weather: Vec4::ZERO,
        detail: shared.detail.clone(),
        volume: shared.volume.clone(),
        forecast: default(),
        relief: None,
        rivers: shared.empty.clone(),
        treads: shared.empty.clone(),
        planet: None,
        ocean: default(),
        inverse_rotation: Vec4::W,
        climate: crate::Profile::default().into(),
        blend: layer == 2.0 || layer == 5.0,
    }
}
fn build_sky(
    mut commands: Commands,
    sky: Query<Entity, Added<Starfield>>,
    shared: Res<Materials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    for id in &sky {
        let mut sphere = Sphere::new(500.0).mesh().ico(6).unwrap();
        sphere.invert_winding().unwrap();
        commands.entity(id).insert((
            Mesh3d(meshes.add(sphere)),
            MeshMaterial3d(materials.add(surface(&shared, 3.0))),
        ));
    }
}
fn build_visuals(
    mut commands: Commands,
    shared: Res<Materials>,
    bodies: Query<(Entity, &CelestialBody, Option<&Parts>), Changed<CelestialBody>>,
    mut cached: Query<&mut crate::PlanetBake>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    for (id, body, previous) in &bodies {
        if let Some(parts) = previous {
            if let (BodyKind::Planet(a), BodyKind::Planet(b)) = (parts.1.kind, body.kind)
                && a.same_surface(&b)
                && parts.1.radius == body.radius
                && parts.1.subdivisions == body.subdivisions
            {
                // Only resize the existing air child on weather/physics edits.
                commands
                    .entity(parts.0[1])
                    .insert(Transform::from_scale(Vec3::splat(
                        body.radius * b.atmosphere().outer_radius,
                    )));
                continue;
            }
            for &child in &parts.0 {
                commands.entity(child).try_despawn();
            }
        }
        let mut parts = Vec::new();
        let mut add = |layer, mesh: Handle<Mesh>, scale: f32, relief: Option<Handle<Image>>| {
            let mut material = surface(&shared, layer);
            material.relief = relief;
            let mut visual = commands.spawn((
                ChildOf(id),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials.add(material)),
                Transform::from_scale(Vec3::splat(body.radius * scale)),
            ));
            match body.kind {
                BodyKind::Planet(world) if layer == 0.0 => {
                    visual.insert((
                        crate::TerrainLod::new(mesh, world, Body::Planet),
                        crate::Rivers::new(world),
                    ));
                }
                BodyKind::Moon(world) => {
                    visual.insert(crate::TerrainLod::new(mesh, world, Body::Moon));
                }
                _ => {}
            }
            parts.push(visual.id());
        };
        match body.kind {
            BodyKind::Planet(world) => {
                // Keep the cache cell alive until Rivers takes ownership,
                // even if a background job requests a different recipe.
                let _pending = crate::channels::reserve(world);
                let mesh = cached
                    .get_mut(id)
                    .ok()
                    .and_then(|mut bake| bake.take_mesh(&world, body.subdivisions))
                    .unwrap_or_else(|| world.mesh(Body::Planet, body.subdivisions));
                let relief = images.add(crate::material::cloud_relief(&mesh));
                add(0., meshes.add(mesh), 1., Some(relief.clone()));
                add(
                    2.,
                    shared.shell.clone(),
                    world.atmosphere().outer_radius,
                    Some(relief),
                );
            }
            BodyKind::Moon(world) => add(
                1.0,
                meshes.add(world.mesh(Body::Moon, body.subdivisions)),
                1.0,
                None,
            ),
            BodyKind::Sun(_) => {
                add(4.0, shared.sphere.clone(), 1.0, None);
                add(5.0, shared.sphere.clone(), 1.55, None);
            }
        }
        commands.entity(id).insert(Parts(parts, *body));
    }
}

pub(crate) fn illuminate(
    time: Res<Time>,
    light: Res<SurfaceLight>,
    quality: Res<CloudQuality>,
    mut settings: ResMut<SkySettings>,
    bodies: Query<(&CelestialBody, &GlobalTransform, &Parts)>,
    handles: Query<&MeshMaterial3d<Surface>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    if settings.animate {
        settings.seconds += time.delta_secs();
    }
    let cloud_mode = match (settings.clouds, *quality) {
        (false, _) => 0.,
        (true, CloudQuality::Full) => 1.,
        (true, CloudQuality::Fast) => 2.,
    };
    let suns: Vec<_> = bodies
        .iter()
        .filter_map(|(b, t, _)| matches!(b.kind, BodyKind::Sun(_)).then_some(t.translation()))
        .collect();
    for (body, global, parts) in &bodies {
        let (scale, rotation, center) = global.to_scale_rotation_translation();
        let inverse = rotation.inverse();
        let sun = suns
            .iter()
            .min_by(|a, b| {
                a.distance_squared(center)
                    .total_cmp(&b.distance_squared(center))
            })
            .and_then(|&pos| (pos - center).try_normalize())
            .unwrap_or(settings.light_direction);
        let (seed, clouds, temperature, activity) = match body.kind {
            BodyKind::Sun(star) => (star.seed, 0.0, star.kelvin, star.activity),
            BodyKind::Planet(w) | BodyKind::Moon(w) => (w.seed, cloud_mode, 0.0, 0.0),
        };
        let mut ocean = crate::Ocean::default();
        if let BodyKind::Planet(w) = body.kind {
            ocean = w.ocean(settings.seconds);
            if body.mass > 0. {
                for (source, other, _) in &bodies {
                    if matches!(source.kind, BodyKind::Sun(_) | BodyKind::Moon(_)) {
                        let local = inverse * (other.translation() - center)
                            / (body.radius * scale.x.abs());
                        ocean.add_tide(local, source.mass / body.mass);
                    }
                }
            }
        }
        for &child in &parts.0 {
            let Ok(handle) = handles.get(child) else {
                continue;
            };
            let Some(mut s) = materials.get_mut(&handle.0) else {
                continue;
            };
            s.ocean = ocean;
            if let BodyKind::Planet(world) = body.kind {
                s.planet = Some(world);
            }
            s.center_radius = center.extend(body.radius * scale.x.abs());
            s.sun_layer = (inverse * sun.normalize_or_zero()).extend(s.sun_layer.w);
            s.inverse_rotation = Vec4::from_array(inverse.to_array());
            if let BodyKind::Planet(world) | BodyKind::Moon(world) = body.kind {
                s.climate = world.profile.into();
                s.climate.set_light(*light);
                s.forecast = world.weather(settings.seconds);
            }
            s.weather = Vec4::new(
                settings.seconds,
                if temperature > 0.0 { activity } else { clouds },
                (seed % 65536) as f32 * 0.013,
                temperature,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_switch_overrides_quality_on_existing_ground_and_sky() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<SkySettings>()
            .init_resource::<CloudQuality>()
            .init_resource::<Assets<Surface>>()
            .init_resource::<SurfaceLight>()
            .add_systems(PostUpdate, illuminate);
        let shared = Materials {
            detail: default(),
            volume: default(),
            empty: default(),
            sphere: default(),
            shell: default(),
        };
        let handles = [0., 2.].map(|layer| {
            app.world_mut()
                .resource_mut::<Assets<Surface>>()
                .add(surface(&shared, layer))
        });
        let parts = handles
            .iter()
            .map(|handle| app.world_mut().spawn(MeshMaterial3d(handle.clone())).id())
            .collect();
        let planet = CelestialBody::planet(42, 100., 1.);
        app.world_mut().spawn((planet, Parts(parts, planet)));
        use CloudQuality::{Fast, Full};
        for (enabled, quality, expected) in [
            (true, Full, 1.),
            (true, Fast, 2.),
            (false, Fast, 0.),
            (false, Full, 0.),
            (true, Full, 1.),
        ] {
            app.world_mut().resource_mut::<SkySettings>().clouds = enabled;
            app.insert_resource(quality);
            app.update();
            let materials = app.world().resource::<Assets<Surface>>();
            for handle in &handles {
                assert_eq!(materials.get(handle).unwrap().weather.y, expected);
            }
        }
    }

    #[test]
    fn live_height_edits_keep_the_terrain_and_resize_the_air_child() {
        let mut app = App::new();
        app.insert_resource(Materials {
            detail: default(),
            volume: default(),
            empty: default(),
            sphere: default(),
            shell: default(),
        })
        .init_resource::<Assets<Image>>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Surface>>()
        .add_systems(Update, build_visuals);
        let mut recipe = crate::World::default();
        recipe.profile.water.runoff = 0.;
        let body = |world| CelestialBody::new(BodyKind::Planet(world), 2., 1.).with_resolution(8);
        let root = app.world_mut().spawn(body(recipe)).id();
        app.update();
        let ids = app.world().get::<Parts>(root).unwrap().0.clone();
        for height_m in [12000., 0., 3000.] {
            recipe.profile.atmosphere_height = crate::AtmosphereHeight::Explicit { height_m };
            app.world_mut().entity_mut(root).insert(body(recipe));
            app.update();
            assert_eq!(app.world().get::<Parts>(root).unwrap().0, ids);
            assert_eq!(
                app.world().get::<Transform>(ids[1]).unwrap().scale,
                Vec3::splat(2. * recipe.atmosphere().outer_radius)
            );
        }
    }

    #[test]
    fn render_layers_follow_the_root_only_on_generated_parts() {
        let mut app = App::new();
        app.add_systems(Update, sync_layers);
        let world = app.world_mut();
        let root = world.spawn(RenderLayers::layer(2)).id();
        let visual = world.spawn((ChildOf(root), Mesh3d::default())).id();
        let unit = world
            .spawn((ChildOf(root), Mesh3d::default(), RenderLayers::layer(4)))
            .id();
        world
            .entity_mut(root)
            .insert(Parts(vec![visual], CelestialBody::planet(1, 1., 1.)));
        for i in [2, 3] {
            app.world_mut()
                .entity_mut(root)
                .insert(RenderLayers::layer(i));
            app.update();
            assert_eq!(
                app.world().get::<RenderLayers>(visual),
                Some(&RenderLayers::layer(i))
            );
        }
        app.world_mut().entity_mut(root).remove::<RenderLayers>();
        app.update();
        assert!(app.world().get::<RenderLayers>(visual).is_none());
        assert_eq!(
            app.world().get::<RenderLayers>(unit),
            Some(&RenderLayers::layer(4))
        );
    }
}
