//! Fixed, camera-independent collision tiles and local picking.
use crate::{Deformation, SurfaceQuery, SurfaceSite, TerrainRevision, World};
use bevy::{
    asset::RenderAssetUsages,
    math::DVec3,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Nearest intersection with a collision triangle, in unit body coordinates.
#[derive(Clone, Copy, Debug)]
pub struct TerrainHit {
    /// Position on the triangle, including underwater beds.
    pub point: Vec3,
    /// Outward face normal.
    pub normal: Dir3,
    /// Distance along the normalized ray, in body radii.
    pub distance: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct Bounds {
    pub(crate) lo: Vec3,
    pub(crate) hi: Vec3,
}
impl Bounds {
    fn empty() -> Self {
        Self {
            lo: Vec3::splat(f32::INFINITY),
            hi: Vec3::splat(f32::NEG_INFINITY),
        }
    }
    fn include(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    pub(crate) fn intersects(self, origin: DVec3, d: DVec3, mut far: f64) -> bool {
        let mut near = 0f64;
        for i in 0..3 {
            let a = self.lo[i] as f64 - origin[i];
            let b = self.hi[i] as f64 - origin[i];
            if d[i] == 0. {
                if a > 0. || b < 0. {
                    return false;
                }
            } else {
                let (u, v) = (a / d[i], b / d[i]);
                near = near.max(u.min(v));
                far = far.min(u.max(v));
                if near > far {
                    return false;
                }
            }
        }
        true
    }
}
struct Block {
    x: std::ops::Range<usize>,
    y: std::ops::Range<usize>,
    directions: Bounds,
    bounds: Bounds,
}
impl Block {
    fn vertices(&self, stride: usize) -> impl Iterator<Item = usize> + '_ {
        (self.y.start..=self.y.end)
            .flat_map(move |y| (self.x.start..=self.x.end).map(move |x| y * stride + x))
    }
    fn triangles(&self, stride: usize) -> impl Iterator<Item = [usize; 3]> + '_ {
        self.y.clone().flat_map(move |y| {
            self.x
                .clone()
                .flat_map(move |x| triangles(y * stride + x, stride))
        })
    }
}
fn triangles(a: usize, stride: usize) -> [[usize; 3]; 2] {
    let b = a + stride;
    [[a, a + 1, b], [b, a + 1, b + 1]]
}

/// Fixed tangent grid. Reuse this for queries and replace your physics
/// backend's collider only when [Self::refresh] reports changed samples.
/// Grid positions are in unit body space. The tile excludes moving water.
pub struct CollisionTile {
    world: World,
    sea: bool,
    cursor: Option<TerrainRevision>,
    n: usize,
    base: Vec<SurfaceSite>,
    sites: Vec<SurfaceSite>,
    points: Vec<Vec3>,
    blocks: Vec<Block>,
}
fn position(s: SurfaceSite) -> Vec3 {
    *s.direction * (1. + s.elevation)
}
impl CollisionTile {
    /// Rotate local +Z to the patch center. Supply half-width in nominal
    /// radii and 1–256 cells per edge. Reject invalid or collapsed grids.
    pub fn new(
        surface: SurfaceQuery<'_>,
        frame: Quat,
        half_width: f32,
        cells: u16,
    ) -> Option<Self> {
        if !frame.is_normalized()
            || !(1e-6..=0.1).contains(&half_width)
            || !(1..=256).contains(&cells)
        {
            return None;
        }
        let n = cells as usize;
        let stride = n + 1;
        let at = |i: usize| (2. * i as f32 / n as f32 - 1.) * half_width;
        let mut base = Vec::with_capacity(stride * stride);
        for y in 0..=n {
            for x in 0..=n {
                let dir = Dir3::new(frame * Vec3::new(at(x), at(y), 1.)).ok()?;
                base.push(surface.base.site(dir));
            }
        }
        let sites: Vec<_> = base.iter().map(|&s| surface.adjust(s)).collect();
        let points = sites.iter().copied().map(position).collect();
        let mut tile = Self {
            world: surface.base.world,
            sea: surface.base.has_sea_level(),
            cursor: surface.layer.map(Deformation::revision),
            n,
            base,
            sites,
            points,
            blocks: Vec::new(),
        };
        const STEP: usize = 8;
        for y in (0..n).step_by(STEP) {
            for x in (0..n).step_by(STEP) {
                let mut block = Block {
                    x: x..(x + STEP).min(n),
                    y: y..(y + STEP).min(n),
                    directions: Bounds::empty(),
                    bounds: Bounds::empty(),
                };
                let mut directions = Bounds::empty();
                for i in block.vertices(stride) {
                    directions.include(*tile.base[i].direction);
                }
                block.directions = directions;
                block.bounds = tile.bounds(&block)?;
                tile.blocks.push(block);
            }
        }
        Some(tile)
    }
    fn bounds(&self, block: &Block) -> Option<Bounds> {
        let mut b = Bounds::empty();
        for i in block.vertices(self.n + 1) {
            b.include(self.points[i]);
        }
        for tri in block.triangles(self.n + 1) {
            let [p, q, r] = tri.map(|i| self.points[i]);
            let area = (q - p).cross(r - p).dot(p);
            if !area.is_finite() || area <= 0. {
                return None;
            }
        }
        Some(b)
    }
    /// Number of cells along one side. The grid has one more vertex per edge.
    pub fn cells(&self) -> usize {
        self.n
    }
    /// Current vertex samples in row-major order, starting at (-half, -half).
    pub fn sites(&self) -> &[SurfaceSite] {
        &self.sites
    }
    /// Update after a batch of impacts. Returns the number of changed vertices.
    /// Replacing or removing a damage layer restores from the cached base.
    /// None means the recipe changed or a triangle collapsed. Discard and
    /// rebuild at a suitable resolution before continuing simulation.
    pub fn refresh(&mut self, surface: SurfaceQuery<'_>) -> Option<usize> {
        if surface.base.world != self.world || surface.base.has_sea_level() != self.sea {
            return None;
        }
        let next = surface.layer.map(Deformation::revision);
        if self.cursor == next {
            return Some(0);
        }
        let changes = self.cursor.and_then(|c| surface.layer?.changes_since(c));
        let mut updated = Vec::new();
        let mut bounds = Vec::new();
        for (index, b) in self.blocks.iter().enumerate() {
            let region = b.directions;
            if changes.is_some_and(|hits| {
                !hits.iter().any(|h| {
                    let center = *h.center;
                    center.distance_squared(center.clamp(region.lo, region.hi)) <= h.reach().powi(2)
                })
            }) {
                continue;
            }
            for i in b.vertices(self.n + 1) {
                let site = surface.adjust(self.base[i]);
                if site != self.sites[i] {
                    updated.push((i, self.sites[i]));
                    self.sites[i] = site;
                    self.points[i] = position(site);
                }
            }
            // Blocks share border vertices. Refit both sides even if the
            // neighbor already wrote the new height into the shared sample.
            let Some(extent) = self.bounds(b) else {
                for (i, old) in updated {
                    self.sites[i] = old;
                    self.points[i] = position(old);
                }
                return None;
            };
            bounds.push((index, extent));
        }
        for (i, b) in bounds {
            self.blocks[i].bounds = b;
        }
        self.cursor = next;
        Some(updated.len())
    }
    /// Export exactly the triangles used by [Self::raycast] for a physics backend.
    pub fn mesh(&self) -> Mesh {
        let mut indices = Vec::with_capacity(self.n * self.n * 6);
        for row in 0..self.n {
            for col in 0..self.n {
                for tri in triangles(row * (self.n + 1) + col, self.n + 1) {
                    indices.extend(tri.map(|i| i as u32));
                }
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD,
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            self.points.iter().map(|v| v.to_array()).collect::<Vec<_>>(),
        )
        .with_inserted_indices(Indices::U32(indices))
    }
    /// First double-sided bed hit on this tile within the supplied range.
    /// Transform the ray into body space and divide origin and range by
    /// the nominal radius. Use the nearest result across active tiles.
    pub fn raycast(&self, ray: Ray3d, max_distance: f32) -> Option<TerrainHit> {
        if !ray.origin.is_finite() || max_distance.is_nan() || max_distance < 0. {
            return None;
        }
        let o = ray.origin.as_dvec3();
        let d = ray.direction.as_dvec3();
        let mut far = max_distance as f64;
        let mut hit = None;
        for b in &self.blocks {
            if !b.bounds.intersects(o, d, far) {
                continue;
            }
            for tri in b.triangles(self.n + 1) {
                if let Some(next) = intersection(tri.map(|i| self.points[i]), o, d, far) {
                    far = next.distance as f64;
                    hit = Some(next);
                }
            }
        }
        hit
    }
}

pub(crate) fn intersection(tri: [Vec3; 3], o: DVec3, d: DVec3, far: f64) -> Option<TerrainHit> {
    let [a, b, c] = tri.map(|p| p.as_dvec3());
    let (e, f) = (b - a, c - a);
    let h = d.cross(f);
    let det = e.dot(h);
    if det == 0. {
        return None;
    }
    let delta = o - a;
    let u = delta.dot(h) / det;
    let q = delta.cross(e);
    let v = d.dot(q) / det;
    const EPS: f64 = 1e-10;
    if u < -EPS || v < -EPS || u + v > 1. + EPS {
        return None;
    }
    let t = f.dot(q) / det;
    if t < 0. || t > far {
        return None;
    }
    Some(TerrainHit {
        distance: t as f32,
        point: (o + d * t).as_vec3(),
        normal: Dir3::new_unchecked(e.cross(f).normalize().as_vec3()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, Impact, WaterKind};
    fn strike(center: Dir3) -> Impact {
        Impact {
            center,
            radius: 0.0008,
            depth: 0.00032,
        }
    }
    #[test]
    fn changed_blocks_match_a_fresh_grid_and_reset() {
        let base = World::default().sampler(Body::Moon);
        let mut layer = Deformation::default();
        let frame = Quat::from_rotation_y(1.4);
        let mut tile = CollisionTile::new(layer.surface(&base), frame, 0.008, 64).unwrap();
        let first = layer.revision();
        assert!(layer.track(
            Dir3::Z,
            Dir3::new(Vec3::new(0.001, 0., 1.)).unwrap(),
            0.0001,
            0.
        ));
        assert!(layer.impact(Impact {
            depth: 0.,
            ..strike(Dir3::Z)
        }));
        assert_eq!(layer.revision(), first);
        assert!(layer.impact(strike(Dir3::NEG_X)));
        assert_eq!(tile.refresh(layer.surface(&base)), Some(0));
        let second = layer.revision();
        let center = tile.sites()[32 * 65 + 32].direction;
        for i in [32, 33, 40, 42] {
            assert!(layer.impact(strike(tile.sites()[32 * 65 + i].direction)));
        }
        assert_eq!(layer.changes_since(first).unwrap().len(), 5);
        assert_eq!(layer.changes_since(second).unwrap().len(), 4);
        let n = tile.refresh(layer.surface(&base)).unwrap();
        assert!(n > 0 && n < 400);
        assert_eq!(tile.refresh(layer.surface(&base)), Some(0));
        let fresh = CollisionTile::new(layer.surface(&base), frame, 0.008, 64).unwrap();
        assert_eq!(tile.points, fresh.points);
        assert_eq!(tile.sites(), fresh.sites());
        let ray = Ray3d::new(*center * 1.1, -center);
        let hit = tile.raycast(ray, 1.).unwrap();
        assert!(hit.point.distance(tile.points[32 * 65 + 32]) < 5e-7);
        assert!(hit.normal.dot(*center) > 0.);
        assert!(tile.raycast(ray, hit.distance * 0.9).is_none());
        assert!(tile.raycast(Ray3d::new(ray.origin, center), 1.).is_none());
        assert_eq!(
            tile.raycast(ray, 1.).unwrap().point,
            fresh.raycast(ray, 1.).unwrap().point
        );
        let other = Deformation::default();
        assert!(other.changes_since(first).is_none());
        assert_eq!(tile.refresh(other.surface(&base)), Some(n));
        assert_eq!(tile.sites, tile.base);
        assert!(
            tile.refresh(World::default().sampler(Body::Planet).surface())
                .is_none()
        );
    }

    #[test]
    fn triangle_edges_underside_and_grazing_misses() {
        let base = World::default().sampler(Body::Moon);
        let tile = CollisionTile::new(base.surface(), Quat::IDENTITY, 0.005, 16).unwrap();
        for p in [
            tile.points[8 * 17 + 8],
            tile.points[0],
            tile.points[16],
            tile.points[17 * 17 - 1],
        ] {
            let ray = Ray3d::new(p + Vec3::Z * 0.1, Dir3::NEG_Z);
            let hit = tile.raycast(ray, f32::INFINITY).unwrap();
            assert!(hit.point.distance(p) < 2e-7);
            let under = Ray3d::new(p - Vec3::Z * 0.1, Dir3::Z);
            assert!(tile.raycast(under, 1.).is_some());
        }
        assert!(
            tile.raycast(Ray3d::new(Vec3::Z * 1.2, Dir3::X), 1.)
                .is_none()
        );
    }

    #[test]
    fn live_ford_and_draft_follow_excavation() {
        let mut world = World::default();
        world.profile.relief = 0.46;
        world.profile.roughness = 0.3;
        world.sea_level = -0.004;
        let base = world.sampler(Body::Planet);
        let p = base.river_path(2081).nth(3).unwrap().direction;
        let old = base.crossing(p).unwrap();
        let mut layer = Deformation::default();
        assert!(layer.impact(Impact {
            radius: 0.00016,
            depth: 0.00007,
            center: p
        }));
        let live = layer.surface(&base);
        let now = live.crossing(p).unwrap();
        assert!(now.depth_m > old.depth_m + 5.);
        assert!(!base.navigable(p, old.depth_m + 1., 0.));
        assert!(live.navigable(p, old.depth_m + 1., 0.));
        let water = live.water_at(p);
        assert!(matches!(water.kind, WaterKind::River(_)));
        assert_eq!(water.depth_m, live.site(p).depth * live.physical_radius());
        assert_eq!(live.site(p), live.probe(p, 0.00002).unwrap().site);
        assert_eq!(base.crossing(p).unwrap().depth_m, old.depth_m);
    }
}
