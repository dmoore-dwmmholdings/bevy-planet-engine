use crate::{
    Profile, Terrain,
    noise::{fbm, noise, unit},
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use hexasphere::shapes::IcoSphere;
use std::f32::consts::TAU;

/// Shape to sample or mesh with a [`World`] recipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    /// Land and seabed with a mean water surface.
    Planet,
    /// Cratered rock with no water plane.
    Moon,
}

/// The seed and settings that describe a landscape.
///
/// [`crate::Preset::world`] fills in a climate, terrain and sea level for
/// the seed you supply. You can use [`Self::mesh`] and [`Self::sampler`]
/// without starting a Bevy app. The [`crate::prelude`] exports this type
/// as `PlanetWorld` so Bevy's ECS `World` can stay in scope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct World {
    /// Source seed for repeatable geography and climate.
    pub seed: u32,
    /// Terrain shape, biome palette and environmental settings.
    pub profile: Profile,
    /// Sea level as a fraction of planet radius.
    pub sea_level: f32,
    /// Number of lunar impacts. Ignored for planets.
    pub impacts: u32,
}

impl Default for World {
    fn default() -> Self {
        Self {
            seed: 42,
            profile: Profile::default(),
            sea_level: 0.002,
            impacts: 1600,
        }
    }
}

fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    let overlap = (k - (a - b).abs()).max(0.0);
    a.min(b) - overlap * overlap / (4.0 * k)
}

fn ramp(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sites(seed: u32, count: u32) -> Vec<Vec3> {
    (0..count)
        .map(|i| {
            let id = i.wrapping_mul(3) ^ seed;
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / count as f32;
            let phi = i as f32 * 2.3999631 + TAU * unit(seed);
            let r = (1.0 - y * y).sqrt();
            let jitter = Vec3::new(unit(id), unit(id ^ 0xa351), unit(id ^ 0xe551)) - 0.5;
            (Vec3::new(r * phi.cos(), y, r * phi.sin()) + jitter * 2.5 / (count as f32).sqrt())
                .normalize()
        })
        .collect()
}

#[derive(Clone, Copy)]
struct Impact {
    center: Vec3,
    radius: f32,
    depth: f32,
}

impl Impact {
    fn profile(self, d: f32) -> f32 {
        // d is in crater radii. Blend the flat floor into the bowl and round
        // the lip where the bowl meets the decaying blanket of ejecta.
        let bowl = -smooth_min(0.7, 1.0 - d * d, 0.2);
        let rim = 0.24 * ((1.55 - d) / 0.55).max(0.0).powi(3);
        let peak = ramp(0.06, 0.13, self.radius) * 0.24 * (1.0 - ramp(0.0, 0.23, d));
        (smooth_min(bowl, rim, 0.18) + peak) * self.depth
    }
}

// Bin the support of each crater in a Cartesian grid so a sample only
// evaluates nearby impacts, even when thousands dot the surface.
const SIDE: usize = 24;
fn cell(p: Vec3) -> UVec3 {
    ((p + 1.0) * (SIDE as f32 * 0.5))
        .as_uvec3()
        .min(UVec3::splat(SIDE as u32 - 1))
}
fn index(c: UVec3) -> usize {
    c.x as usize + SIDE * (c.y as usize + SIDE * c.z as usize)
}

struct Moon {
    seed: u32,
    bins: Vec<Vec<Impact>>,
}
impl Moon {
    fn new(seed: u32, count: u32) -> Self {
        let mut bins = vec![vec![]; SIDE.pow(3)];
        for i in 0..count {
            let id = seed ^ i.wrapping_mul(131);
            let y = unit(id) * 2.0 - 1.0;
            let phi = TAU * unit(id ^ 0xc781c);
            let r = (1.0 - y * y).sqrt();
            let center = Vec3::new(r * phi.cos(), y, r * phi.sin());
            let radius = 0.011 + 0.14 * unit(id ^ 0x5204).powi(8);
            let depth = radius * (0.22 + 0.14 * unit(id ^ 0x7421));
            let lo = cell(center - radius * 1.55);
            let hi = cell(center + radius * 1.55);
            for z in lo.z..=hi.z {
                for y in lo.y..=hi.y {
                    for x in lo.x..=hi.x {
                        bins[index(UVec3::new(x, y, z))].push(Impact {
                            center,
                            radius,
                            depth,
                        });
                    }
                }
            }
        }
        Self { seed, bins }
    }
    fn sample(&self, p: Vec3) -> Vec2 {
        let basin = fbm(p * 2.5, self.seed, 5);
        let rough = fbm(p * 24.0, self.seed ^ 321, 5);
        let mut h = basin * 0.009 + rough * 0.0018 * ramp(-0.55, 0.0, basin);
        let mut albedo = 0.32 + 0.28 * ramp(-0.38, -0.13, basin) + rough * 0.075;
        for impact in &self.bins[index(cell(p))] {
            let d = p.distance(impact.center) / impact.radius;
            if d < 1.55 {
                let height = impact.profile(d);
                h += height;
                albedo += 0.18 * height / impact.depth
                    + 0.13 * ramp(0.8, 1.08, d) * (1.0 - ramp(1.08, 1.5, d));
            }
        }
        Vec2::new(h, albedo)
    }
}

fn planet(p: Vec3, world: &World, plates: &[Vec3]) -> Vec2 {
    let seed = world.seed;
    let profile = world.profile;
    let scale = profile.frequency.clamp(0.35, 3.5);
    let warp = Vec3::new(
        fbm(p * 3.0, seed, 4),
        fbm(p * 3.0, seed ^ 12, 4),
        fbm(p * 3.0, seed ^ 57, 4),
    );
    let q = (p + warp * 0.12).normalize();
    let (mut first, mut second) = (4.0, 4.0);
    for &site in plates {
        let d = q.distance_squared(site);
        if d < first {
            second = first;
            first = d;
        } else if d < second {
            second = d;
        }
    }
    let margin = 1.0 - ramp(0.0, 0.19, second.sqrt() - first.sqrt());
    let land = fbm(q * (1.68 * scale), seed ^ 162, 7) + 0.15 * warp.z;
    let mut ridge = 0.0;
    let mut amp = 0.5;
    let mut freq = 9.0;
    for layer in 0..5 {
        let v = 1.0 - noise((p + warp * 0.04) * freq, seed ^ layer).abs();
        ridge += amp * v.powi(4);
        freq *= 2.1;
        amp *= 0.53;
    }
    let peaks = 0.056 * margin * ridge.powi(2) * ramp(-0.03, 0.24, land);
    let base = match profile.terrain {
        Terrain::Continents => land * 0.029 + peaks,
        Terrain::Dunes => {
            let wind = (p.x * 0.81 + p.z * 0.33 + p.y * 0.44 + warp.x * 0.12) * scale;
            let dunes = (0.5 + 0.5 * (wind * 145.0).sin()).powi(3);
            land * 0.018 + 0.003 * dunes + 0.010 * ramp(0.12, 0.19, land) + 0.26 * peaks
        }
        Terrain::Glaciers => {
            let fracture = 1.0 - ramp(0.0, 0.075, noise(q * 13.0, seed ^ 781).abs());
            land * 0.013 + 0.006 * ramp(-0.14, 0.03, land) + peaks * 0.55 - 0.004 * fracture
        }
        Terrain::Calderas => {
            let d = first.sqrt();
            let cones = (1.0 - d / 0.24).max(0.0).powi(2) - 0.85 * (1.0 - ramp(0.0, 0.055, d));
            land * 0.019 + 0.064 * cones + 0.31 * peaks - 0.010 * margin.powi(4)
        }
        Terrain::Spires => {
            land * 0.024 + 0.034 * ridge.powi(4) * ramp(-0.2, 0.18, land) + 0.6 * peaks
        }
        Terrain::Islands => land * 0.022 + 0.005 * fbm(q * 14.0, seed ^ 193, 4) + 0.39 * peaks,
    };
    let h = (base * profile.relief.clamp(0.1, 2.0) - world.sea_level).clamp(-0.07, 0.066);
    let moisture = 0.5 + 0.68 * fbm(p * 3.1, seed ^ 9047, 6);
    Vec2::new(h, moisture)
}

/// Cached spherical regions or crater bins for repeated local-space queries.
pub struct SurfaceSampler {
    pub(crate) world: World,
    plates: Vec<Vec3>,
    moon: Option<Moon>,
    pub(crate) channels: Option<std::sync::Arc<crate::channels::Bake>>,
}
impl SurfaceSampler {
    /// Raw moisture noise before climate adjustments. Moons have no moisture channel.
    pub fn moisture(&self, direction: Dir3) -> Option<f32> {
        self.moon.is_none().then(|| self.raw(*direction).y)
    }

    pub(crate) fn raw(&self, p: Vec3) -> Vec2 {
        let mut result = match &self.moon {
            Some(m) => m.sample(p),
            None => planet(p, &self.world, &self.plates),
        };
        // Short wavelengths are visible as actual geometry as the mesh refines.
        let amount = self.world.profile.roughness.clamp(0.0, 2.0);
        if amount > 0. && (self.moon.is_some() || result.x > 0.) {
            let seed = self.world.seed ^ 0x6728;
            let grit = fbm(p * 165.0, seed, 7);
            let relief = if self.moon.is_some() {
                grit * 0.00065
            } else {
                let fine = match self.world.profile.terrain {
                    Terrain::Dunes => {
                        let phase = 1100.0 * (p.x * 0.81 + p.z * 0.33 + p.y * 0.44)
                            + noise(p * 32.0, seed) * 15.0;
                        0.00034 * phase.sin() + grit * 0.00045
                    }
                    Terrain::Glaciers => {
                        -0.0012 * (1.0 - ramp(0.0, 0.11, grit.abs())) + 0.00055 * grit
                    }
                    Terrain::Calderas => 0.0022 * grit,
                    Terrain::Spires => 0.0030 * grit.abs(),
                    _ => 0.0014 * grit,
                };
                fine * ramp(0.0, 0.002, result.x)
            };
            result.x += relief * amount;
        }
        result
    }

    pub(crate) fn has_sea_level(&self) -> bool {
        self.moon.is_none()
    }

    fn bed(&self, p: Vec3, h: f32) -> (f32, f32) {
        if let Some(bake) = &self.channels {
            bake.get().unwrap().carve(p, h)
        } else {
            (
                h,
                if self.moon.is_some() {
                    0.
                } else {
                    (-h).max(0.)
                },
            )
        }
    }

    pub(crate) fn sample(&self, p: Vec3) -> Vec2 {
        let mut data = self.raw(p);
        if data.x > 0. && self.channels.is_some() {
            // Both the base mesh and LOD vertices sit on the bed. The
            // separate ribbon occupies the waterline returned by site().
            data.x = self.bed(p, data.x).0;
        }
        data
    }

    /// Conservative overlap with a baked river or lake, including channels
    /// narrower than the distance between probe samples. Supply a footprint
    /// radius in nominal radii. Ocean depth is checked separately with [`Self::site`].
    pub fn overlaps_river(&self, direction: Dir3, radius: f32) -> bool {
        self.channels.as_ref().is_some_and(|bake| {
            bake.get()
                .unwrap()
                .intersects_footprint(*direction, radius.max(0.))
        })
    }

    /// Standing water retained by river-fed basins, in downstream-first order.
    pub fn lakes(&self) -> &[crate::Lake] {
        self.channels
            .as_ref()
            .map_or(&[], |b| &b.get().unwrap().lakes)
    }

    /// Static upstream drainage and discharge used to generate this surface.
    pub fn rivers(&self) -> Option<&crate::RiverNetwork> {
        self.channels.as_ref().map(|c| &c.get().unwrap().network)
    }

    /// Follow a baked centerline in downstream order, including both endpoints.
    /// The index is into [`Self::rivers`]' reach list. Invalid indices and
    /// bodies without rivers produce an empty iterator. Unlike the coarse
    /// drainage graph, this path includes bends, tapered sources and banks.
    pub fn river_path(
        &self,
        reach: usize,
    ) -> impl Iterator<Item = crate::rivers::RiverSection> + '_ {
        self.path(
            self.rivers()
                .filter(|net| reach < net.reaches().len())
                .map(|_| reach),
        )
    }

    /// Follow a secondary channel from the split to the sea or rejoin.
    pub fn branch_path(
        &self,
        index: usize,
    ) -> impl Iterator<Item = crate::rivers::RiverSection> + '_ {
        self.path(
            self.rivers()
                .filter(|_| index < self.branches().len())
                .map(|net| net.reaches().len() + index),
        )
    }

    fn path(
        &self,
        channel: Option<usize>,
    ) -> impl Iterator<Item = crate::rivers::RiverSection> + '_ {
        let chain = self
            .channels
            .as_ref()
            .and_then(|bake| bake.get()?.path(channel?));
        let radius = self.world.profile.physics.radius();
        chain
            .into_iter()
            .flat_map(|s| {
                s.iter()
                    .rev()
                    .map(|seg| seg.a)
                    .chain(std::iter::once(s[0].b))
            })
            .map(move |s| crate::rivers::RiverSection {
                direction: Dir3::new_unchecked(s.point),
                level: s.level,
                width_m: 2. * radius * s.width,
            })
    }

    /// Visible surface radius in units of the body's mean radius, including water.
    pub fn radius(&self, direction: Dir3) -> f32 {
        self.site(direction).radius()
    }

    /// Measure elevation and mean water depth at a point on the body. Moving
    /// the camera or advancing the waves leaves this sample unchanged.
    pub fn site(&self, direction: Dir3) -> crate::SurfaceSite {
        let (elevation, depth) = self.bed(*direction, self.raw(*direction).x);
        crate::SurfaceSite {
            direction,
            elevation,
            depth,
        }
    }
}

impl World {
    /// Bake and share river corridors on wet planets. Reuse for repeated queries.
    pub fn sampler(&self, body: Body) -> SurfaceSampler {
        let mut sampler = self.raw_sampler(body);
        if body == Body::Planet && self.profile.water.runoff > 0. {
            sampler.channels = Some(crate::channels::shared(*self));
        }
        sampler
    }
    pub(crate) fn raw_sampler(&self, body: Body) -> SurfaceSampler {
        SurfaceSampler {
            channels: None,
            world: *self,
            plates: sites(self.seed, 24),
            moon: (body == Body::Moon).then(|| Moon::new(self.seed ^ 0x5899, self.impacts)),
        }
    }
    /// Generate a closed unit-radius mesh. UV0 stores signed elevation and
    /// moisture (planet) or albedo (moon). Ocean depth survives sea clipping.
    pub fn mesh(&self, body: Body, subdivisions: u16) -> Mesh {
        self.sampler(body).mesh(subdivisions)
    }
}

impl SurfaceSampler {
    /// Build ocean-clipped terrain with exposed riverbeds. The river plugin draws the water.
    pub fn mesh(&self, subdivisions: u16) -> Mesh {
        self.build_mesh(subdivisions, false, None)
    }

    /// Generate terrain for collision, including the riverbed and ocean floor.
    /// Resolution is fixed. For channels smaller than the triangle spacing,
    /// query [`Self::site`] directly at the desired position.
    pub fn bed_mesh(&self, subdivisions: u16) -> Mesh {
        self.build_mesh(subdivisions, true, None)
    }

    pub(crate) fn build_mesh(
        &self,
        subdivisions: u16,
        bed: bool,
        craters: Option<&crate::deformation::Craters>,
    ) -> Mesh {
        let grid = IcoSphere::new(subdivisions as usize, |_| ());
        let points = grid.raw_points();

        let mut data = vec![[0.0; 2]; points.len()];
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(12);
        let size = points.len().div_ceil(workers).max(1024);
        std::thread::scope(|scope| {
            for (samples, dirs) in data.chunks_mut(size).zip(points.chunks(size)) {
                let sampler = self;
                scope.spawn(move || {
                    for (out, &dir) in samples.iter_mut().zip(dirs) {
                        let p = Vec3::from(dir);
                        let data = if bed {
                            let mut data = sampler.raw(p);
                            data.x = sampler.bed(p, data.x).0 + craters.map_or(0., |c| c.offset(p));
                            data
                        } else {
                            sampler.sample(p)
                        };
                        *out = data.to_array();
                    }
                });
            }
        });
        let positions: Vec<[f32; 3]> = points
            .iter()
            .zip(&data)
            .map(|(&p, &[h, _])| {
                let height = if !bed && self.moon.is_none() {
                    h.max(0.)
                } else {
                    h
                };
                (p * (1.0 + height)).into()
            })
            .collect();
        let mut indices = Vec::with_capacity(grid.indices_per_main_triangle() * 20);
        for i in 0..20 {
            grid.get_indices(i, &mut indices);
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_indices(Indices::U32(indices))
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, data);
        mesh.compute_area_weighted_normals();
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    #[test]
    fn terrain_types_are_distinct_and_material_edits_preserve_relief() {
        let sample = |world: World| {
            let s = world.raw_sampler(Body::Planet);
            sites(120, 260)
                .into_iter()
                .map(|p| s.sample(p))
                .collect::<Vec<_>>()
        };
        let mut shapes = vec![];
        for terrain in Terrain::ALL {
            let mut w = World::default();
            w.profile.terrain = terrain;
            let values = sample(w);
            assert!(values.iter().all(|v| v.is_finite()));
            assert!(!shapes.contains(&values));
            let mut tinted = w;
            tinted.profile.sky = 0x00ffbc;
            tinted.profile.density = 2.0;
            tinted.profile.palette = crate::Preset::Fungal;
            tinted.profile.temperature = 0.14;
            tinted.profile.moisture = -0.2;
            assert!(w.same_landscape(&tinted));
            assert!(!w.same_surface(&tinted));
            assert_eq!(values, sample(tinted));
            tinted.profile.frequency += 0.2;
            assert!(!w.same_landscape(&tinted));
            assert_ne!(values, sample(tinted));
            shapes.push(values);
        }
    }

    #[test]
    fn crater_has_floor_rim_and_finite_extent() {
        let c = Impact {
            center: Vec3::X,
            radius: 0.04,
            depth: 0.01,
        };
        assert!(c.profile(0.0) < 0.0 && c.profile(1.08) > 0.0);
        assert_eq!(c.profile(1.55), 0.0);
        assert_eq!(c.profile(0.0), c.profile(0.2));
    }
    #[test]
    fn repeatable_closed_spheres_with_outward_normals() {
        for body in [Body::Planet, Body::Moon] {
            let world = World::default();
            let a = world.mesh(body, 17);
            let b = world.mesh(body, 17);
            let c = World {
                seed: u32::MAX,
                ..world
            }
            .mesh(body, 17);
            let pos = |m: &Mesh| {
                m.attribute(Mesh::ATTRIBUTE_POSITION)
                    .unwrap()
                    .as_float3()
                    .unwrap()
                    .to_vec()
            };
            let points = pos(&a);
            assert_eq!(points, pos(&b));
            assert_ne!(points, pos(&c));
            assert_eq!(points.len(), 10 * 18 * 18 + 2);
            let mut edges = std::collections::HashMap::new();
            let indices = a.indices().unwrap().iter().collect::<Vec<_>>();
            let (triangles, rest) = indices.as_chunks::<3>();
            assert!(rest.is_empty());
            for tri in triangles {
                for i in 0..3 {
                    let (s, t) = (tri[i], tri[(i + 1) % 3]);
                    *edges.entry((s.min(t), s.max(t))).or_insert(0) += 1;
                }
            }
            assert!(edges.values().all(|&n| n == 2));
            let normals = a
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .unwrap()
                .as_float3()
                .unwrap();
            for (&p, &n) in points.iter().zip(normals) {
                assert!(Vec3::from(p).dot(n.into()) > 0.0);
            }
        }
    }
    #[test]
    fn ocean_keeps_depth_while_surface_is_flat() {
        let mesh = World::default().mesh(Body::Planet, 24);
        let Some(VertexAttributeValues::Float32x2(data)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!()
        };
        let p = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert!(data.iter().any(|uv| uv[0] > 0.005));
        assert!(data.iter().any(|uv| uv[0] < -0.005));
        for (uv, &point) in data.iter().zip(p) {
            assert!((Vec3::from(point).length() - 1.0 - uv[0].max(0.0)).abs() < 0.00001);
        }
    }
}
