//! Static water ribbons, built once from the same cross sections as the banks.
use crate::{
    RiverNetwork, TerrainLod, TerrainRefinement, World,
    channels::{Bake, Channels, Section, Segment},
    material::Surface,
};
use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    camera::visibility::{NoAutoAabb, RenderLayers, VisibilityRange},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
    transform::TransformSystems,
};
use std::sync::Arc;

#[derive(Default)]
struct Ribbon {
    positions: Vec<Vec3>,
    currents: Vec<Vec3>,
    banks: Vec<Vec2>,
    flow: Vec<Vec2>,
    indices: Vec<u32>,
}

impl Ribbon {
    // The two ends of a cross section are shared even where tributaries
    // meet. A tapered source has just one vertex at the centerline.
    fn section(&mut self, s: Section, along: Vec3, time: f32, speed: f32) -> [u32; 2] {
        let across = s.point.cross(along).normalize_or_zero();
        let tangent = across.cross(s.point);
        let mut edge = [0; 2];
        for (i, sign) in [-1., 1.].into_iter().enumerate() {
            let lateral = sign * s.width;
            let point = (s.point + across * lateral).normalize();
            edge[i] = self.positions.len() as u32;
            self.positions.push(point * (1. + s.level));
            self.currents.push(tangent);
            self.banks.push(Vec2::new(lateral, s.width));
            self.flow.push(Vec2::new(time, speed));
            if s.width == 0. {
                return [edge[0]; 2];
            }
        }
        edge
    }

    fn connect(&mut self, a: [u32; 2], b: [u32; 2]) {
        for mut tri in [[a[0], b[0], a[1]], [a[1], b[0], b[1]]] {
            if tri[0] == tri[2] || tri[1] == tri[2] {
                continue;
            }
            // On very tight bends the inside bank can turn back on itself.
            let [p, q, r] = tri.map(|i| self.positions[i as usize]);
            if (q - p).cross(r - p).dot(p) < 0. {
                tri.swap(1, 2);
            }
            self.indices.extend(tri);
        }
    }

    fn build(map: &Channels) -> Self {
        let mut mesh = Self::default();
        let mut heads = Vec::new();
        let mut mouths = Vec::new();
        let reaches = map.network.reaches();
        for (i, chain) in map.paths().enumerate() {
            let branch = i.checked_sub(reaches.len()).map(|j| map.branches[j]);
            let reach = &reaches[branch.map_or(i, |b| b.reach)];
            let first = &chain[0];
            let mut edge = reach.downstream.filter(|_| branch.is_none()).map_or_else(
                || {
                    mesh.section(
                        first.b,
                        first.b.point - first.a.point,
                        first.travel,
                        reach.speed_m_s,
                    )
                },
                |j| heads[j],
            );
            // Sink the inner end of each fork under the parent surface.
            // Leave the next section at the exact bank elevation.
            if branch.is_some_and(|b| !b.delta) {
                for k in edge {
                    mesh.positions[k as usize] *= 0.999985;
                    // The fork opens into water, so fade its gravel banks.
                    mesh.banks[k as usize].x = 0.;
                }
            }
            if branch.map_or(reach.downstream.is_none(), |b| b.delta) && first.b.level == 0. {
                mouths.push((edge, first, reach.speed_m_s));
            }
            for (i, s) in chain.iter().enumerate() {
                let upstream = chain.get(i + 1).map_or(s.a.point, |next| next.a.point);
                let time = s.travel + s.a.point.distance(s.b.point) / reach.speed_m_s;
                // Speeds above the ordinary 4 m/s range mark whitewater.
                let grade = s.grade().max(chain.get(i + 1).map_or(0., Segment::grade));
                let speed = if grade >= 0.13 {
                    4. + grade.min(3.)
                } else {
                    reach.speed_m_s
                };
                let head = mesh.section(s.a, s.b.point - upstream, time, speed);
                mesh.connect(head, edge);
                edge = head;
            }
            if branch.is_some() {
                for k in edge {
                    mesh.positions[k as usize] *= 0.999985;
                    // The fork opens into water, so fade its gravel banks.
                    mesh.banks[k as usize].x = 0.;
                }
            }
            heads.push(edge);
        }
        // A bank nested in another channel is open water. Encode a
        // submerged lip with the width sign to suppress the render offset
        // inside a pool, without adding attributes or a shader lookup.
        for (p, bank) in mesh.positions.iter().zip(&mut mesh.banks) {
            let dir = p.normalize();
            let (_, _, Some(id)) = map.locate(dir, 1.) else {
                continue;
            };
            if id & crate::channels::LAKE != 0 {
                bank.y = -bank.y;
                bank.x = 0.;
            } else {
                let s = &map.segments[id as usize];
                let (t, d) = s.nearest(dir);
                let w = s.a.width.lerp(s.b.width, t);
                if w > 0. {
                    bank.x *= ((d / w - 0.55) * 2.5).clamp(0., 1.);
                }
            }
        }
        // A widening lip and a submerged tip replace the square channel
        // end. Negative travel identifies the seaward part of the plume.
        for (edge, s, speed) in mouths {
            let along = (s.b.point - s.a.point).normalize();
            let mut lip = s.b;
            lip.point = (s.b.point + along * s.b.width).normalize();
            lip.width *= 1.12;
            let wide = mesh.section(lip, along, -0.36, speed);
            mesh.connect(edge, wide);
            let mut tip = s.b;
            tip.point = (s.b.point + along * (s.b.width * 4.).clamp(0.002, 0.004)).normalize();
            tip.width = 0.;
            let end = mesh.section(tip, along, -1., speed);
            mesh.connect(wide, end);
        }
        // Zero flow selects standing water in the shared material. The fan
        // interpolates the same radial fraction used for the bank samples.
        for lake in &map.lakes {
            let c = *lake.center;
            let tangent = c.any_orthonormal_vector();
            let start = mesh.positions.len() as u32;
            let n = lake.shoreline().len() as u32;
            for (i, p) in std::iter::once(c)
                .chain(lake.shoreline().iter().copied())
                .enumerate()
            {
                mesh.positions.push(p * (1. + lake.level));
                mesh.currents.push(tangent);
                mesh.banks
                    .push(Vec2::new(if i == 0 { 0. } else { 1. }, lake.extent));
                mesh.flow.push(Vec2::new(
                    if i == 0 { 0. } else { map.shore_opening(p) },
                    0.,
                ));
                if i > 0 {
                    mesh.indices
                        .extend([start, start + i as u32, start + 1 + i as u32 % n]);
                }
            }
        }
        mesh
    }

    // Assign complete triangles to cube-face quadrants after projection.
    // Shared vertices are copied verbatim so adjacent tiles morph identically.
    fn tiles(self) -> Vec<Self> {
        let mut bins: [Self; 24] = std::array::from_fn(|_| Self::default());
        let mut remap = vec![(usize::MAX, 0u32); self.positions.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| self.positions[i as usize]);
            let p = a + b + c;
            let axis = p.abs().max_position();
            let id = axis * 8 + p.cmplt(Vec3::ZERO).bitmask() as usize;
            let tile = &mut bins[id];
            for &k in tri {
                let i = k as usize;
                if remap[i].0 != id {
                    remap[i] = (id, tile.positions.len() as u32);
                    tile.positions.push(self.positions[i]);
                    tile.currents.push(self.currents[i]);
                    tile.banks.push(self.banks[i]);
                    tile.flow.push(self.flow[i]);
                }
                tile.indices.push(remap[i].1);
            }
        }
        bins.into_iter().filter(|t| !t.indices.is_empty()).collect()
    }

    fn bounds(&self) -> Aabb {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        for (&p, n) in self.positions.iter().zip(&self.currents) {
            let coarse = p.normalize() * n.length();
            lo = lo.min(p).min(coarse);
            hi = hi.max(p).max(coarse);
        }
        let margin = Vec3::splat(0.0001);
        Aabb::from_min_max(lo - margin, hi + margin)
    }

    fn into_mesh(self) -> Option<Mesh> {
        if self.indices.is_empty() {
            return None;
        }
        let indices = if self.positions.len() <= 65536 {
            Indices::U16(self.indices.into_iter().map(|i| i as u16).collect())
        } else {
            Indices::U32(self.indices)
        };
        Some(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.currents)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.banks)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.flow)
            .with_inserted_indices(indices),
        )
    }
}

// The base mesh can bridge an entire valley. Project the water edges
// onto it once, so cameras without refinement still see a continuous river.
// Bin the smaller set of water vertices and walk the terrain triangles once.
struct Base {
    positions: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Base {
    fn read(mesh: &Mesh) -> Option<Self> {
        let Indices::U32(indices) = mesh.try_indices().ok()? else {
            return None;
        };
        Some(Self {
            positions: mesh
                .try_attribute(Mesh::ATTRIBUTE_POSITION)
                .ok()?
                .as_float3()?
                .to_vec(),
            indices: indices.clone(),
        })
    }

    fn project(&self, ribbon: &mut Ribbon) {
        const N: usize = 64;
        let cell = |p: Vec3| {
            ((p + 1.) * (N as f32 * 0.5))
                .as_uvec3()
                .min(UVec3::splat(N as u32 - 1))
        };
        let index = |p: UVec3| p.x as usize + N * (p.y as usize + N * p.z as usize);
        let mut heads = vec![usize::MAX; N * N * N];
        // A water triangle can straddle a ridge even when all three
        // corners touch ground. Probe its interior in the same pass.
        let tris = ribbon.indices.as_chunks::<3>().0;
        let n = ribbon.positions.len();
        let mut probes = Vec::with_capacity(n + tris.len());
        probes.extend_from_slice(&ribbon.positions);
        for tri in tris {
            let [a, b, c] = tri.map(|i| ribbon.positions[i as usize]);
            probes.push((a + b + c) / 3.);
        }
        let mut links = Vec::with_capacity(probes.len());
        for (i, &p) in probes.iter().enumerate() {
            let bin = index(cell(p.normalize()));
            links.push(std::mem::replace(&mut heads[bin], i));
        }
        let mut radii = vec![0.; links.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|id| Vec3::from(self.positions[id as usize]));
            let [u, v, w] = [a, b, c].map(Vec3::normalize);
            // Cover the spherical arc bulge even on low-resolution worlds.
            let pad = Vec3::splat(1. - u.dot(v).min(v.dot(w)).min(w.dot(u)) + 1e-6);
            let lo = cell(u.min(v).min(w) - pad);
            let hi = cell(u.max(v).max(w) + pad);
            let edges = [a.cross(b), b.cross(c), c.cross(a)];
            let normal = (b - a).cross(c - a);
            for z in lo.z..=hi.z {
                for y in lo.y..=hi.y {
                    for x in lo.x..=hi.x {
                        let mut i = heads[index(UVec3::new(x, y, z))];
                        while i != usize::MAX {
                            let p = probes[i];
                            if radii[i] == 0. && edges.iter().all(|e| e.dot(p) >= -1e-7) {
                                radii[i] = normal.dot(a) / normal.dot(p.normalize());
                            }
                            i = links[i];
                        }
                    }
                }
            }
        }
        for (p, r) in probes.iter().zip(&mut radii) {
            if !r.is_finite() || *r <= 0. {
                *r = p.length();
            }
        }
        let mut clearance = vec![0f32; n];
        for (tri, &surface) in tris.iter().zip(&radii[n..]) {
            let [a, b, c] = tri.map(|k| {
                let i = k as usize;
                probes[i].normalize() * radii[i]
            });
            // Leave a margin for a crest just off the centroid. Apply
            // the maximum once at shared corners, never sum over faces.
            let rise = ((surface - ((a + b + c) / 3.).length()) * 1.5).clamp(0., 0.0004);
            for &k in tri {
                clearance[k as usize] = clearance[k as usize].max(rise);
            }
        }
        // Direction is used for lighting, length carries the coarse radius.
        for (i, current) in ribbon.currents.iter_mut().enumerate() {
            *current *= radii[i] + clearance[i];
        }
    }
}

struct Built {
    meshes: Vec<(Mesh, Aabb)>,
}

/// Baked river network and the pending water mesh on a generated terrain entity.
#[derive(Component)]
pub struct Rivers {
    task: Option<Task<Built>>,
    bake: Arc<Bake>,
    published: bool,
    recipe: World,
    water: Vec<Entity>,
}
impl Rivers {
    /// Attach to a terrain mesh. Generation starts when its material and
    /// geometry are ready. Dry worlds have no water draw.
    pub fn new(world: World) -> Self {
        Self {
            task: None,
            bake: crate::channels::reserve(world),
            published: false,
            recipe: world,
            water: Vec::new(),
        }
    }
    /// Whether the initial network is still being built.
    pub fn pending(&self) -> bool {
        !self.published
    }
    /// Current channel states once generation completes.
    pub fn network(&self) -> Option<&RiverNetwork> {
        self.published.then(|| &self.bake.get().unwrap().network)
    }
    /// Generated standing water. Empty on dry worlds and while pending.
    pub fn lakes(&self) -> &[crate::Lake] {
        if self.published {
            &self.bake.get().unwrap().lakes
        } else {
            &[]
        }
    }
    /// First water child, absent during generation and on dry worlds.
    pub fn water_entity(&self) -> Option<Entity> {
        self.water.first().copied()
    }
    /// All render children, including independently culled tiles.
    pub fn water_entities(&self) -> &[Entity] {
        &self.water
    }
}

#[derive(Component)]
struct Water;

/// Insert this resource before generating planets to enable frustum culling
/// of up to 24 static water tiles per planet. Useful for close surface views.
/// Orbit views can require more draw calls than the default single mesh.
#[derive(Resource, Default)]
pub struct TiledWater;

/// Draws the baked network on each wet planet.
pub struct RiverPlugin;
impl Plugin for RiverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (publish, sync_water)
                .chain()
                .before(TransformSystems::Propagate),
        )
        .add_systems(
            PostUpdate,
            sync_refinement
                .after(TerrainRefinement)
                .after(crate::plugin::illuminate)
                .before(bevy::asset::AssetEventSystems),
        );
    }
}

fn publish(
    tiled: Option<Res<TiledWater>>,
    mut commands: Commands,
    mut rivers: Query<(Entity, &Mesh3d, &MeshMaterial3d<Surface>, &mut Rivers)>,
    sources: Query<&TerrainLod>,
    surfaces: Res<Assets<Surface>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (parent, terrain, material, mut state) in &mut rivers {
        let Some(world) = surfaces.get(&material.0).and_then(|s| s.planet) else {
            continue;
        };
        if !state.recipe.same_surface(&world) {
            *state = Rivers::new(world);
        }
        if !state.published && state.task.is_none() {
            // A late rebake must use the complete base, even when the
            // displayed mesh omits a separately refined cap.
            let handle = sources
                .get(parent)
                .map_or(&terrain.0, TerrainLod::base_mesh);
            let Some(mesh) = meshes.get(handle) else {
                continue;
            };
            let base = if world.profile.water.runoff > 0. {
                Base::read(mesh)
            } else {
                None
            };
            let tiled = tiled.is_some();
            let bake = state.bake.clone();
            state.task = Some(AsyncComputeTaskPool::get().spawn(async move {
                let mut ribbon = Ribbon::build(bake.get_or_init(|| Channels::new(world)));
                if !ribbon.indices.is_empty() {
                    if let Some(base) = base {
                        base.project(&mut ribbon);
                    } else {
                        // Custom meshes may not expose indexed base triangles.
                        for (current, p) in ribbon.currents.iter_mut().zip(&ribbon.positions) {
                            *current *= p.length();
                        }
                    }
                }
                let tiles = if tiled { ribbon.tiles() } else { vec![ribbon] };
                let meshes = tiles
                    .into_iter()
                    .filter(|t| !t.indices.is_empty())
                    .map(|t| {
                        let bounds = t.bounds();
                        (t.into_mesh().unwrap(), bounds)
                    })
                    .collect();
                Built { meshes }
            }));
        }
        if let Some(task) = &mut state.task
            && let Some(built) = check_ready(task)
        {
            state.task = None;
            state.published = true;
            state.water = built
                .meshes
                .into_iter()
                .map(|(mesh, bounds)| {
                    commands
                        .spawn((
                            Water,
                            bounds,
                            NoAutoAabb,
                            VisibilityRange::abrupt(0., f32::MAX),
                            ChildOf(parent),
                            Mesh3d(meshes.add(mesh)),
                            material.clone(),
                        ))
                        .id()
                })
                .collect();
        }
    }
}

type WaterParent = (
    &'static Rivers,
    Option<&'static MeshMaterial3d<Surface>>,
    Option<&'static RenderLayers>,
);
type WaterChild = (
    Entity,
    &'static ChildOf,
    Option<&'static MeshMaterial3d<Surface>>,
    Option<&'static RenderLayers>,
);

// Visibility and pose propagate through ChildOf. Layers and material handles
// are not inherited. Discard stale children when an editor replaces Rivers.
fn sync_water(
    mut commands: Commands,
    parents: Query<WaterParent>,
    water: Query<WaterChild, With<Water>>,
) {
    for (id, parent, material, layers) in &water {
        let Ok((state, desired, mask)) = parents.get(parent.parent()) else {
            commands.entity(id).try_despawn();
            continue;
        };
        if !state.water.contains(&id) {
            commands.entity(id).try_despawn();
        } else {
            // Preserve GPU-only meshes through temporary material swaps.
            if let Some(desired) = desired {
                if material.is_none_or(|m| m.0 != desired.0) {
                    commands.entity(id).insert(desired.clone());
                }
            } else if material.is_some() {
                commands.entity(id).remove::<MeshMaterial3d<Surface>>();
            }
            if layers != mask {
                if let Some(mask) = mask {
                    commands.entity(id).insert(mask.clone());
                } else {
                    commands.entity(id).remove::<RenderLayers>();
                }
            }
        }
    }
}

fn sync_refinement(
    bodies: Query<(&Rivers, &MeshMaterial3d<Surface>, Option<&TerrainLod>)>,
    mut materials: ResMut<Assets<Surface>>,
    mut ranges: Query<&mut VisibilityRange, With<Water>>,
) {
    for (rivers, handle, lod) in &bodies {
        if !rivers.water.is_empty()
            && let Some(mut surface) = materials.get_mut(&handle.0)
        {
            surface
                .climate
                .set_river_ring(lod.map_or((0., Vec4::ZERO), TerrainLod::water_focus));
            // Per-view distance culling in world units. Even a 320 m
            // channel on the reference world is subpixel at this distance.
            let end = surface.center_radius.w.abs() * 12.;
            for &id in &rivers.water {
                if end > 0.
                    && let Ok(mut range) = ranges.get_mut(id)
                    && range.end_margin.end != end
                {
                    *range = VisibilityRange::abrupt(0., end);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, channels::STEPS};

    #[test]
    fn late_water_can_skip_extracted_base_geometry() {
        let mut mesh = World::default().mesh(Body::Moon, 8);
        mesh.asset_usage = RenderAssetUsages::RENDER_WORLD;
        assert!(Base::read(&mesh).is_some());
        let _gpu = mesh.take_gpu_data().unwrap();
        assert!(Base::read(&mesh).is_none());
    }

    #[test]
    fn pending_rivers_pin_their_planet() {
        let a = World {
            seed: 301,
            ..default()
        };
        let sampler = a.sampler(Body::Planet);
        let weak = Arc::downgrade(sampler.channels.as_ref().unwrap());
        let pending = Rivers::new(a);
        drop(sampler);
        let _other = Rivers::new(World { seed: 302, ..a });
        assert!(pending.pending());
        assert!(Arc::ptr_eq(&pending.bake, &weak.upgrade().unwrap()));
        assert!(Arc::ptr_eq(&pending.bake, &crate::channels::shared(a)));
    }

    #[test]
    fn water_follows_layer_changes_and_replacement() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, RiverPlugin))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Surface>>();
        let world = World::default();
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(world.mesh(Body::Planet, 16));
        let material = app
            .world_mut()
            .resource_mut::<Assets<Surface>>()
            .add(Surface {
                center_radius: Vec4::W,
                sun_layer: Vec4::Y,
                weather: default(),
                detail: default(),
                volume: default(),
                forecast: default(),
                relief: None,
                rivers: default(),
                treads: default(),
                planet: Some(world),
                ocean: default(),
                inverse_rotation: Vec4::W,
                climate: world.profile.into(),
                blend: false,
            });
        app.insert_resource(TiledWater);
        let parent = app
            .world_mut()
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(material.clone()),
                Rivers::new(world),
                RenderLayers::layer(3),
            ))
            .id();
        let start = std::time::Instant::now();
        let water = loop {
            app.update();
            if let Some(id) = app.world().get::<Rivers>(parent).unwrap().water_entity() {
                break id;
            }
            assert!(start.elapsed().as_secs() < 20);
            std::thread::yield_now();
        };
        let tiles = app
            .world()
            .get::<Rivers>(parent)
            .unwrap()
            .water_entities()
            .to_vec();
        assert!(tiles.len() > 1 && tiles.len() <= 24);
        assert_eq!(app.world().get::<ChildOf>(water).unwrap().parent(), parent);
        assert_eq!(
            app.world().get::<RenderLayers>(water),
            Some(&RenderLayers::layer(3))
        );
        assert_eq!(
            app.world().get::<MeshMaterial3d<Surface>>(water).unwrap().0,
            material
        );
        app.world_mut().entity_mut(parent).remove::<RenderLayers>();
        app.update();
        assert!(app.world().get::<RenderLayers>(water).is_none());
        assert!(
            tiles
                .iter()
                .all(|&id| app.world().get::<NoAutoAabb>(id).is_some())
        );
        app.world_mut()
            .entity_mut(parent)
            .remove::<MeshMaterial3d<Surface>>();
        app.update();
        assert!(
            tiles
                .iter()
                .all(|&id| app.world().get::<MeshMaterial3d<Surface>>(id).is_none())
        );
        app.world_mut()
            .entity_mut(parent)
            .insert(MeshMaterial3d(material.clone()));
        app.update();
        assert!(
            tiles
                .iter()
                .all(|&id| app.world().get::<MeshMaterial3d<Surface>>(id).unwrap().0 == material)
        );
        let mut dry = world;
        dry.profile.water.runoff = 0.;
        app.world_mut()
            .resource_mut::<Assets<Surface>>()
            .get_mut(&material)
            .unwrap()
            .planet = Some(dry);
        app.world_mut().entity_mut(parent).insert(Rivers::new(dry));
        app.update();
        assert!(tiles.iter().all(|&id| app.world().get_entity(id).is_err()));
        assert!(
            app.world()
                .get::<Rivers>(parent)
                .unwrap()
                .water_entity()
                .is_none()
        );
    }

    #[test]
    #[ignore = "release stress sweep across all presets"]
    fn water_stress() {
        for (k, preset) in crate::Preset::ALL.into_iter().enumerate() {
            for seed in [13 + k as u32, 100003 + k as u32] {
                let mut w = preset.world(seed);
                if seed > 100000 {
                    w.profile.relief = 0.45;
                    w.sea_level = -0.02;
                }
                let bake = crate::channels::shared(w);
                let map = bake.get().unwrap();
                let sampler = w.sampler(Body::Planet);
                let ribbon = Ribbon::build(map);
                eprintln!(
                    "{preset:?} {seed} segments {} lakes {}",
                    map.segments.len(),
                    map.lakes.len()
                );
                assert!(
                    map.segments
                        .iter()
                        .all(|s| s.a.level >= s.b.level && s.b.level >= 0.)
                );
                for (i, l) in map.lakes.iter().enumerate() {
                    assert_eq!(sampler.water_at(l.center).kind, crate::WaterKind::Lake(i));
                    if let Some(j) = l.downstream {
                        assert!(j < i && map.lakes[j].level <= l.level);
                    }
                }
                for seg in map.segments.iter().step_by(127) {
                    let p = Dir3::new(seg.a.point + seg.b.point).unwrap();
                    let info = sampler.water_at(p);
                    assert!(info.depth_m.is_finite() && info.depth_m >= 0.);
                    if let Some(c) = sampler.crossing(p) {
                        assert!(c.span_m > 0. && c.slope.is_finite());
                        assert!(c.banks.iter().all(|&p| sampler.site(p).depth == 0.));
                    }
                }
                for (i, s) in map.segments.iter().enumerate() {
                    if s.a.level <= 0.000002 {
                        continue;
                    }
                    let p = Dir3::new(s.a.point + s.b.point).unwrap();
                    assert_ne!(
                        sampler.water_at(p).kind,
                        crate::WaterKind::Ocean,
                        "{preset:?} {seed} offshore {i} {:?} {:?}",
                        s.a.level,
                        s.b.level
                    );
                }
                let count = ribbon.indices.len();
                let tiles = ribbon.tiles();
                assert_eq!(count, tiles.iter().map(|t| t.indices.len()).sum::<usize>());
                for t in tiles {
                    for tri in t.indices.as_chunks::<3>().0 {
                        let [a, b, c] = tri.map(|i| t.positions[i as usize]);
                        assert!(
                            (b - a).cross(c - a).dot(a) > 0.,
                            "{preset:?} {seed} {tri:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn dry_world_has_no_water_mesh() {
        let mut world = World::default();
        world.profile.water.runoff = 0.;
        let bake = crate::channels::shared(world);
        assert!(Ribbon::build(bake.get().unwrap()).into_mesh().is_none());
    }

    #[test]
    fn ribbons_use_shared_edges_and_continuous_travel_times() {
        let world = World::default();
        let bake = crate::channels::shared(world);
        let map = bake.get().unwrap();
        let ribbon = Ribbon::build(map);
        let mut first = Vec::new();
        let mut cursor = 0;
        let mut triangle = 0;
        let mut joins = 0;
        for (i, r) in map.network.reaches().iter().enumerate() {
            let mut tail = if let Some(j) = r.downstream {
                joins += 1;
                first[j]
            } else {
                cursor += 2;
                cursor - 2
            };
            for s in &map.segments[i * STEPS..(i + 1) * STEPS] {
                let head = cursor;
                cursor += if s.a.width == 0. { 1 } else { 2 };
                for (k, section) in [(tail, s.b), (head, s.a)] {
                    assert_eq!(ribbon.banks[k].y.abs(), section.width);
                    assert!((ribbon.positions[k].length() - 1. - section.level).abs() < 1e-6);
                    assert!(ribbon.currents[k].is_normalized());
                    if section.width > 0. {
                        let center = (ribbon.positions[k] + ribbon.positions[k + 1]).normalize();
                        assert!(center.distance(section.point) < 1e-6);
                        assert_eq!(ribbon.flow[k], ribbon.flow[k + 1]);
                    }
                }
                assert_eq!(ribbon.flow[tail].x, s.travel);
                assert!(ribbon.flow[head].x >= s.travel);
                let count = if s.a.width == 0. { 3 } else { 6 };
                let indices = &ribbon.indices[triangle..triangle + count];
                assert!(indices.contains(&(tail as u32)) && indices.contains(&(tail as u32 + 1)));
                triangle += count;
                tail = head;
            }
            first.push(tail);
        }
        assert!(joins > 100);
        let mouths = map
            .network
            .reaches()
            .iter()
            .filter(|r| r.downstream.is_none())
            .count();
        let mouths = mouths + map.branches.iter().filter(|b| b.delta).count();
        cursor += map.branches.len() * (crate::branches::BRANCH_STEPS + 1) * 2;
        triangle += map.branches.len() * crate::branches::BRANCH_STEPS * 6;
        cursor += mouths * 3;
        triangle += mouths * 9;
        for lake in &map.lakes {
            let count = lake.shoreline().len() + 1;
            for k in cursor..cursor + count {
                assert_eq!(ribbon.flow[k].y, 0.);
                assert!((0.0..=1.).contains(&ribbon.flow[k].x));
                assert!((ribbon.positions[k].length() - 1. - lake.level).abs() < 1e-6);
            }
            cursor += count;
            triangle += (count - 1) * 3;
        }
        assert_eq!(cursor, ribbon.positions.len());
        assert_eq!(triangle, ribbon.indices.len());
        for tri in ribbon.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|k| ribbon.positions[k as usize]);
            assert!((b - a).cross(c - a).dot(a) > 0.);
        }
        eprintln!(
            "{} vertices, {} triangles, {} bytes",
            cursor,
            triangle / 3,
            cursor * 40 + triangle * 4
        );
    }

    #[test]
    fn coarse_water_clears_a_ridge_between_its_vertices() {
        let corners = [
            Vec3::new(-0.003, -0.002, 1.),
            Vec3::new(0.003, -0.002, 1.),
            Vec3::new(0., 0.004, 1.),
        ];
        let mut base = Base {
            positions: corners.map(|p| p.to_array()).to_vec(),
            indices: vec![0, 1, 3, 1, 2, 3, 2, 0, 3],
        };
        base.positions.push([0., 0., 1.00015]);
        let mut ribbon = Ribbon {
            positions: corners.to_vec(),
            currents: vec![Vec3::Y; 3],
            indices: vec![0, 1, 2],
            ..default()
        };
        base.project(&mut ribbon);
        let center = ribbon
            .positions
            .iter()
            .zip(&ribbon.currents)
            .map(|(p, n)| p.normalize() * n.length())
            .sum::<Vec3>()
            / 3.;
        assert!(center.z >= 1.00015 && center.z < 1.0004);
    }

    #[test]
    fn projected_vertices_follow_base_triangle_planes() {
        let base = Base {
            positions: vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            indices: vec![0, 1, 2],
        };
        let mut ribbon = Ribbon::default();
        for p in [Vec3::ONE, Vec3::new(1., 2., 3.), Vec3::X] {
            ribbon.positions.push(p.normalize() * 1.01);
            ribbon.currents.push(Vec3::Y);
        }
        base.project(&mut ribbon);
        for (&p, &n) in ribbon.positions.iter().zip(&ribbon.currents) {
            let projected = p.normalize() * n.length();
            assert!((projected.element_sum() - 1.).abs() < 1e-6);
        }
    }
}
