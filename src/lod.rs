//! Continuous local refinement of the original closed terrain mesh.
use crate::{Body, SurfaceSampler, World};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    transform::TransformSystems,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct LodSettings {
    /// Zero disables geometry refinement. At most ten rounds.
    pub levels: u8,
    /// Per-body cap, in addition to the base mesh.
    pub max_extra_vertices: usize,
}
impl Default for LodSettings {
    fn default() -> Self {
        Self {
            levels: 8,
            max_extra_vertices: 160_000,
        }
    }
}

#[derive(Clone, Copy)]
struct Focus {
    dir: Vec3,
    altitude: f32,
    settings: LodSettings,
}

impl Focus {
    fn near(self, other: Self) -> bool {
        let tolerance = 0.26 * self.altitude.max(0.006);
        self.settings == other.settings
            && self.dir.distance_squared(other.dir) < tolerance * tolerance
            && (self.altitude - other.altitude).abs() < tolerance * 0.55
    }
}

/// One object-space camera target, one in-flight task, and a reusable base mesh.
/// Recreate alongside Mesh3d when replacing the source geometry.
#[derive(Component)]
pub struct TerrainLod {
    base: Handle<Mesh>,
    world: World,
    body: Body,
    source: Option<Arc<Source>>,
    shown: Option<Focus>,
    task: Option<Task<(Focus, Mesh)>>,
    pub extra_vertices: usize,
}
impl TerrainLod {
    pub fn new(base: Handle<Mesh>, world: World, body: Body) -> Self {
        Self {
            base,
            world,
            body,
            source: None,
            shown: None,
            task: None,
            extra_vertices: 0,
        }
    }
    pub fn pending(&self) -> bool {
        self.task.is_some()
    }
}
pub struct TerrainLodPlugin;
impl Plugin for TerrainLodPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LodSettings>()
            .add_systems(PostUpdate, refine.after(TransformSystems::Propagate));
    }
}
fn refine(
    settings: Res<LodSettings>,
    mut meshes: ResMut<Assets<Mesh>>,
    cameras: Query<(&GlobalTransform, &Camera), With<Camera3d>>,
    mut bodies: Query<(
        &GlobalTransform,
        &InheritedVisibility,
        &mut Mesh3d,
        &mut TerrainLod,
    )>,
) {
    for (t, visible, mut mesh, mut lod) in &mut bodies {
        let local_from_world = t.affine().inverse();
        let local = cameras
            .iter()
            .filter(|(_, c)| c.is_active)
            .map(|(camera, _)| local_from_world.transform_point3(camera.translation()))
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .unwrap_or(Vec3::splat(99.));
        if !visible.get() || settings.levels == 0 || local.length() > 1.58 {
            if lod.shown.take().is_some() {
                mesh.0 = lod.base.clone();
            }
            lod.extra_vertices = 0;
            lod.task = None;
            lod.source = None;
            continue;
        }
        if lod.source.is_none() {
            let Some(base) = meshes.get(&lod.base) else {
                continue;
            };
            lod.source = Some(Arc::new(Source::read(base, lod.world, lod.body)));
        }
        let src = lod.source.as_ref().unwrap().clone();
        let Ok(direction) = Dir3::new(local) else {
            continue;
        };
        let focus = Focus {
            dir: *direction,
            altitude: (local.length() - src.sampler.radius(direction)).max(0.001),
            settings: *settings,
        };
        if let Some(task) = &mut lod.task {
            let Some((requested, result)) = check_ready(task) else {
                continue;
            };
            lod.task = None;
            // Discard obsolete close views after teleporting to a distant region.
            if requested.dir.distance(focus.dir) < 0.4 {
                lod.extra_vertices = result.count_vertices() - src.pos.len();
                mesh.0 = meshes.add(result);
                lod.shown = Some(requested);
            }
        }
        if lod.shown.is_none_or(|last| !last.near(focus)) {
            lod.task = Some(
                AsyncComputeTaskPool::get().spawn(async move { (focus, src.generate(focus)) }),
            );
        }
    }
}

struct Source {
    sampler: SurfaceSampler,
    body: Body,
    pos: Vec<Vec3>,
    data: Vec<Vec2>,
    triangles: Vec<[u32; 3]>,
}
impl Source {
    fn read(mesh: &Mesh, world: World, body: Body) -> Self {
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .iter()
            .copied()
            .map(Vec3::from)
            .collect();
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("Expected terrain UV0")
        };
        let data = uv.iter().copied().map(Vec2::from).collect();
        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("Expected terrain indices")
        };
        Self {
            sampler: world.sampler(body),
            body,
            pos,
            data,
            triangles: indices.as_chunks::<3>().0.to_vec(),
        }
    }

    fn generate(&self, focus: Focus) -> Mesh {
        let mut pos = self.pos.clone();
        let mut data = self.data.clone();
        let mut active = self.triangles.clone();
        let mut finished = Vec::with_capacity(active.len());
        // Each successive ring has half the footprint and twice the linear density.
        let mut radius = (52.0 * (10.0 / pos.len() as f32).sqrt()).min(0.55);
        for _ in 0..focus.settings.levels.min(10) {
            if radius <= focus.altitude * 0.52 {
                break;
            }
            let old_len = pos.len();
            let limit = self
                .pos
                .len()
                .saturating_add(focus.settings.max_extra_vertices);
            let mut edges = HashMap::new();
            let mut samples = Vec::new();
            let mut next = Vec::new();
            let start = finished.len();
            let mut overflow = false;
            for &[a, b, c] in &active {
                let mut edge = |i: u32, j: u32| {
                    let mid = (pos[i as usize] + pos[j as usize]) * 0.5;
                    let dir = mid.normalize();
                    let d2 = dir.distance_squared(focus.dir) + (focus.altitude * 0.52).powi(2);
                    if d2 >= radius * radius {
                        return None;
                    }
                    let key = (i.min(j), i.max(j));
                    Some(*edges.entry(key).or_insert_with(|| {
                        let id = old_len + samples.len();
                        if id >= limit {
                            overflow = true;
                        }
                        // Morph to the old edge at the outside of the ring.
                        let w = ((1.0 - d2.sqrt() / radius) / 0.35).clamp(0., 1.);
                        samples.push((i, j, dir, w * w * (3.0 - 2.0 * w)));
                        id as u32
                    }))
                };
                let cuts = [edge(a, b), edge(b, c), edge(c, a)];
                if overflow {
                    break;
                }
                if cuts == [None; 3] {
                    finished.push([a, b, c]);
                } else {
                    split([a, b, c], cuts, &mut next);
                }
            }
            // A budget limit rolls back a complete ring, never half of an edge.
            if overflow {
                finished.truncate(start);
                break;
            }
            pos.resize(old_len + samples.len(), Vec3::ZERO);
            data.resize(pos.len(), Vec2::ZERO);
            let (old_pos, added_pos) = pos.split_at_mut(old_len);
            let (old_uv, added_uv) = data.split_at_mut(old_len);
            let chunk = samples.len().div_ceil(8).max(2048);
            std::thread::scope(|scope| {
                let old_pos = &*old_pos;
                let old_uv = &*old_uv;
                for ((batch, vertices), uv) in samples
                    .chunks(chunk)
                    .zip(added_pos.chunks_mut(chunk))
                    .zip(added_uv.chunks_mut(chunk))
                {
                    scope.spawn(move || {
                        for (k, &(a, b, dir, weight)) in batch.iter().enumerate() {
                            let value = self.sampler.sample(dir);
                            let height = if self.body == Body::Planet {
                                value.x.max(0.)
                            } else {
                                value.x
                            };
                            let (i, j) = (a as usize, b as usize);
                            vertices[k] = ((old_pos[i] + old_pos[j]) * 0.5)
                                .lerp(dir * (1.0 + height), weight);
                            uv[k] = ((old_uv[i] + old_uv[j]) * 0.5).lerp(value, weight);
                        }
                    });
                }
            });
            active = next;
            radius *= 0.5;
            if active.is_empty() {
                break;
            }
        }
        finished.extend(active);
        let mut normals = vec![Vec3::ZERO; pos.len()];
        for &[a, b, c] in &finished {
            let [i, j, k] = [a, b, c].map(|n| n as usize);
            let n = (pos[j] - pos[i]).cross(pos[k] - pos[i]);
            for v in [i, j, k] {
                normals[v] += n;
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_indices(Indices::U32(finished.into_flattened()))
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, data)
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            normals
                .into_iter()
                .map(|n| n.normalize_or_zero())
                .collect::<Vec<_>>(),
        )
    }
}

// Rotate to a canonical edge order. Adjacent triangles always use the same
// midpoint even where only one or two edges satisfy the refinement criterion.
fn split(mut tri: [u32; 3], mut edges: [Option<u32>; 3], out: &mut Vec<[u32; 3]>) {
    for _ in 0..3 {
        let [a, b, c] = tri;
        match edges {
            [Some(x), Some(y), Some(z)] => out.extend([[a, x, z], [x, b, y], [z, y, c], [x, y, z]]),
            [Some(x), Some(y), None] => out.extend([[a, x, c], [x, b, y], [x, y, c]]),
            [Some(x), None, None] => out.extend([[a, x, c], [x, b, c]]),
            _ => {
                tri.rotate_left(1);
                edges.rotate_left(1);
                continue;
            }
        }
        return;
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn verify(mesh: &Mesh) {
        let Some(Indices::U32(ix)) = mesh.indices() else {
            panic!()
        };
        let p = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let mut edges = HashMap::new();
        for tri in ix.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|v| Vec3::from(p[v as usize]));
            assert!((b - a).cross(c - a).dot(a) > 0.0, "inverted triangle");
            for j in 0..3 {
                let (x, y) = (tri[j], tri[(j + 1) % 3]);
                *edges.entry((x.min(y), x.max(y))).or_insert(0) += 1;
            }
        }
        assert!(edges.values().all(|&n| n == 2));
        assert_eq!(p.len() + ix.len() / 3, edges.len() + 2);
    }
    #[test]
    fn approaching_a_scaled_moon_refines_and_departing_restores_the_same_handle() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TerrainLodPlugin))
            .init_resource::<Assets<Mesh>>();
        let world = World::default();
        let base = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(world.mesh(Body::Moon, 16));
        let center = Vec3::new(17., -3., 5.);
        let body = app
            .world_mut()
            .spawn((
                Mesh3d(base.clone()),
                InheritedVisibility::VISIBLE,
                GlobalTransform::from(
                    Transform::from_translation(center).with_scale(Vec3::splat(0.25)),
                ),
                TerrainLod::new(base.clone(), world, Body::Moon),
            ))
            .id();
        let far = GlobalTransform::from_translation(center + Vec3::Z);
        let eye = app.world_mut().spawn((Camera3d::default(), far)).id();
        app.update();
        let state = |app: &App| {
            let lod = app.world().get::<TerrainLod>(body).unwrap();
            let handle = app.world().get::<Mesh3d>(body).unwrap();
            (
                handle.0.id() == base.id(),
                lod.extra_vertices,
                lod.pending(),
            )
        };
        assert_eq!(state(&app), (true, 0, false));
        app.world_mut()
            .entity_mut(eye)
            .insert(GlobalTransform::from_translation(center + Vec3::Z * 0.26));
        app.update();
        assert!(state(&app).2);
        let start = std::time::Instant::now();
        while state(&app).2 {
            assert!(start.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.update();
        }
        let (original, n, _) = state(&app);
        assert!(!original && n > 0);
        app.world_mut().entity_mut(eye).insert(far);
        app.update();
        assert_eq!(state(&app), (true, 0, false));
        assert!(
            app.world()
                .get::<TerrainLod>(body)
                .unwrap()
                .source
                .is_none()
        );
    }

    #[test]
    fn transitions_and_budget_cuts_keep_a_closed_globe() {
        let world = crate::Preset::Fungal.world(73);
        let base = world.mesh(Body::Planet, 31);
        let src = Source::read(&base, world, Body::Planet);
        let mut sizes = vec![];
        for altitude in [1.4, 0.23, 0.06, 0.009] {
            let mesh = src.generate(Focus {
                dir: Vec3::new(-0.23, 0.48, 0.94).normalize(),
                altitude,
                settings: default(),
            });
            verify(&mesh);
            sizes.push(mesh.count_vertices());
        }
        assert_eq!(sizes[0], base.count_vertices());
        assert!(sizes.windows(2).all(|s| s[1] > s[0]));
        let mesh = src.generate(Focus {
            dir: Vec3::Y,
            altitude: 0.009,
            settings: LodSettings {
                levels: 8,
                max_extra_vertices: 3000,
            },
        });
        assert!(mesh.count_vertices() <= base.count_vertices() + 3000);
        verify(&mesh);
    }
}
