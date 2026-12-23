//! Camera-centered streaming for planar games.
use crate::{FlatTerrain, World, material::Climate};
use bevy::{
    camera::visibility::RenderLayers,
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use std::collections::HashMap;

/// Insert on a perspective Camera3d. Use a separate render layer per independent view.
#[derive(Component, Clone, Copy, Debug)]
pub struct FlatWorld {
    /// Grid used for both rendered chunks and gameplay queries.
    pub terrain: FlatTerrain,
    /// Chunks on either side of the camera. Zero draws just the sky.
    pub radius: u32,
    /// Include decorative conifers in temperate and frozen climates.
    pub trees: bool,
    /// Animation time in seconds.
    pub seconds: f32,
    /// Advance the clock automatically when true.
    pub animate: bool,
    /// Direction from the ground to the sun.
    pub sun: Vec3,
}
impl FlatWorld {
    /// Create a four-chunk-radius view using this terrain recipe.
    pub fn new(world: World) -> Self {
        Self {
            terrain: FlatTerrain::new(world),
            radius: 4,
            trees: true,
            seconds: 0.,
            animate: true,
            sun: Vec3::new(0.53, 0.37, -0.78).normalize(),
        }
    }
}
impl Default for FlatWorld {
    fn default() -> Self {
        Self::new(World::default())
    }
}

/// Number of terrain tiles still needed for the current view.
#[derive(Component, Debug, Default, PartialEq)]
pub struct FlatPending(pub usize);

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
struct FlatMaterial {
    #[uniform(0)]
    climate: Climate,
    #[uniform(1)]
    sun_kind: Vec4,
    #[uniform(2)]
    clock: Vec4,
    #[uniform(3)]
    weather: Vec4,
    #[uniform(4)]
    ocean: crate::Ocean,
}

impl Material for FlatMaterial {
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_planet_engine/flat.wesl".into()
    }
}
impl FlatMaterial {
    fn new(scene: &FlatWorld, kind: f32, range: f32) -> Self {
        let w = scene.terrain.world;
        Self {
            climate: w.profile.into(),
            sun_kind: scene.sun.try_normalize().unwrap_or(Vec3::Y).extend(kind),
            clock: Vec4::new(scene.seconds, crate::noise::unit(w.seed) * 317., range, 0.),
            weather: w.weather(scene.seconds).state,
            ocean: w.ocean(scene.seconds),
        }
    }
}

/// Stream terrain, water and sky around each camera carrying [`FlatWorld`].
pub struct FlatTerrainPlugin;
impl Plugin for FlatTerrainPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "flat.wesl");
        app.add_plugins(MaterialPlugin::<FlatMaterial>::default())
            .add_systems(
                PostUpdate,
                stream
                    .after(TransformSystems::Propagate)
                    .before(bevy::asset::AssetEventSystems),
            );
    }
}

enum Tile {
    Building(Task<(Mesh, Option<Mesh>, Option<Mesh>)>),
    Ready(Vec<Entity>),
}
impl Tile {
    fn remove(&self, commands: &mut Commands) {
        if let Self::Ready(ids) = self {
            for &id in ids {
                commands.entity(id).try_despawn();
            }
        }
    }
}

struct View {
    terrain: FlatTerrain,
    layers: RenderLayers,
    trees: bool,
    sky: Entity,
    materials: [Handle<FlatMaterial>; 4],
    tiles: HashMap<IVec2, Tile>,
}
impl View {
    fn remove(&self, commands: &mut Commands) {
        commands.entity(self.sky).try_despawn();
        for t in self.tiles.values() {
            t.remove(commands);
        }
    }

    fn update(
        &mut self,
        center: IVec2,
        radius: i32,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
    ) -> usize {
        self.tiles.retain(|&key, t| {
            if radius > 0 && (key - center).abs().max_element() <= radius {
                true
            } else {
                t.remove(commands);
                false
            }
        });
        if radius == 0 {
            return 0;
        }
        let mut building = 0;
        let mut ready = 0;
        for tile in self.tiles.values_mut() {
            if let Tile::Building(task) = tile {
                let Some((ground, water, forest)) = check_ready(task) else {
                    building += 1;
                    continue;
                };
                let mut ids = Vec::new();
                for (i, mesh) in [Some(ground), water, forest].into_iter().enumerate() {
                    if let Some(mesh) = mesh {
                        ids.push(
                            commands
                                .spawn((
                                    Mesh3d(meshes.add(mesh)),
                                    MeshMaterial3d(self.materials[i].clone()),
                                    self.layers.clone(),
                                ))
                                .id(),
                        );
                    }
                }
                *tile = Tile::Ready(ids);
            }
            ready += 1;
        }
        // Start at the player. Limit in-flight work and discard obsolete tasks
        // when a camera teleports or the host swaps the terrain generator.
        let terrain = self.terrain;
        let trees = self.trees;
        'rings: for r in 0..=radius {
            for z in -r..=r {
                for x in -r..=r {
                    if building >= 12 {
                        break 'rings;
                    }
                    let key = center + IVec2::new(x, z);
                    if x.abs().max(z.abs()) != r || self.tiles.contains_key(&key) {
                        continue;
                    }
                    let job = AsyncComputeTaskPool::get().spawn(async move {
                        let c = terrain.chunk(key);
                        let mut ground = c.terrain_mesh();
                        let forest = if trees {
                            terrain.forest(&c, &mut ground)
                        } else {
                            None
                        };
                        (ground, c.water_mesh(), forest)
                    });
                    self.tiles.insert(key, Tile::Building(job));
                    building += 1;
                }
            }
        }
        ((radius * 2 + 1).pow(2) as usize) - ready
    }
}

type CameraData<'a> = (
    Entity,
    &'a GlobalTransform,
    &'a Projection,
    &'a mut FlatWorld,
    Option<&'a RenderLayers>,
    Option<&'a FlatPending>,
);

fn stream(
    mut commands: Commands,
    cameras: Query<CameraData, With<Camera3d>>,
    mut views: Local<HashMap<Entity, View>>,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<FlatMaterial>>,
) {
    views.retain(|&id, view| {
        if cameras.contains(id) {
            return true;
        }
        view.remove(&mut commands);
        if let Ok(mut entity) = commands.get_entity(id) {
            entity.remove::<FlatPending>();
        }
        false
    });
    for (id, t, projection, mut scene, layers, pending) in cameras {
        if scene.animate {
            scene.seconds += time.delta_secs();
        }
        let pos = t.translation();
        let terrain = scene.terrain;
        let radius = scene.radius.min(10) as i32;
        let layers = layers.cloned().unwrap_or_default();
        let far = match projection {
            Projection::Perspective(p) => p.far,
            _ => 1000.,
        };
        let range = (terrain.chunk_width() * radius.max(1) as f32).min(far * 0.75);
        let view = views.entry(id).or_insert_with(|| {
            let handles = std::array::from_fn(|kind| {
                materials.add(FlatMaterial::new(&scene, kind as f32, range))
            });
            let mut dome = Sphere::new(1.).mesh().ico(4).unwrap();
            dome.invert_winding().unwrap();
            let sky = commands
                .spawn((
                    Mesh3d(meshes.add(dome)),
                    MeshMaterial3d(handles[3].clone()),
                    layers.clone(),
                ))
                .id();
            View {
                terrain,
                layers: layers.clone(),
                trees: scene.trees,
                sky,
                materials: handles,
                tiles: HashMap::new(),
            }
        });
        if !view.terrain.world.same_landscape(&terrain.world)
            || view.terrain.spacing() != terrain.spacing()
            || view.layers != layers
            || view.trees != scene.trees
            || (scene.trees
                && (view.terrain.world.profile.palette != terrain.world.profile.palette
                    || view.terrain.world.profile.moisture != terrain.world.profile.moisture))
        {
            for (_, tile) in view.tiles.drain() {
                tile.remove(&mut commands);
            }
            view.terrain = terrain;
            view.trees = scene.trees;
            view.layers = layers.clone();
            commands.entity(view.sky).insert(layers);
        }
        // Use an absolute transform here: the game camera may itself be parented.
        let sky_transform = Transform::from_translation(pos).with_scale(Vec3::splat(far * 0.9));
        commands
            .entity(view.sky)
            .insert((sky_transform, GlobalTransform::from(sky_transform)));
        for (kind, handle) in view.materials.iter().enumerate() {
            if let Some(mut m) = materials.get_mut(handle) {
                *m = FlatMaterial::new(&scene, kind as f32, range);
            }
        }
        let count = view.update(
            terrain.chunk_at(pos.xz()),
            radius,
            &mut commands,
            &mut meshes,
        );
        if pending.is_none_or(|n| n.0 != count) {
            commands.entity(id).insert(FlatPending(count));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(app: &mut App, camera: Entity) {
        let start = std::time::Instant::now();
        loop {
            app.update();
            if app.world().get::<FlatPending>(camera) == Some(&FlatPending(0)) {
                return;
            }
            assert!(start.elapsed().as_secs() < 10, "tile loading timed out");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn streaming_recycles_tiles_and_removes_generated_entities() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<FlatMaterial>>()
            .add_systems(PostUpdate, stream.after(TransformSystems::Propagate));
        let id = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                FlatWorld {
                    radius: 1,
                    ..default()
                },
            ))
            .id();
        let panels = |app: &mut App| {
            let w = app.world_mut();
            w.query_filtered::<Entity, With<MeshMaterial3d<FlatMaterial>>>()
                .iter(w)
                .collect::<Vec<_>>()
        };
        settle(&mut app, id);
        let initial = panels(&mut app);
        assert!((10..=28).contains(&initial.len()));
        app.world_mut()
            .get_mut::<Transform>(id)
            .unwrap()
            .translation
            .x = -1350.;
        settle(&mut app, id);
        let next = panels(&mut app);
        assert_eq!(next.iter().filter(|i| initial.contains(i)).count(), 1);
        app.world_mut().get_mut::<FlatWorld>(id).unwrap().radius = 0;
        settle(&mut app, id);
        assert_eq!(panels(&mut app).len(), 1);
        app.world_mut().entity_mut(id).remove::<FlatWorld>();
        app.update();
        assert!(panels(&mut app).is_empty());
        assert!(app.world().get::<FlatPending>(id).is_none());
    }
}
