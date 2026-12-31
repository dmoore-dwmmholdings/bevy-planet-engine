//! Immutable river corridors in body space. All distances use planet radii.
use crate::{Body, RiverNetwork, SurfaceSampler, World};
use bevy::prelude::*;
use std::sync::{Arc, Mutex, OnceLock, Weak};

pub(crate) const SIDE: usize = 32;
pub(crate) const BLOCK: usize = 4;
pub(crate) const CELLS: usize = BLOCK * BLOCK * BLOCK;
pub(crate) const GRID: usize = SIDE * SIDE * SIDE;
pub(crate) const STEPS: usize = 5;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct Section {
    pub point: Vec3,
    pub width: f32, // half width
    pub level: f32,
    pub(crate) bank_span: f32,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Segment {
    pub a: Section,
    pub b: Section,
    pub travel: f32,
}

impl Segment {
    pub(crate) fn nearest(&self, p: Vec3) -> (f32, f32) {
        let edge = self.b.point - self.a.point;
        let t = ((p - self.a.point).dot(edge) / edge.length_squared().max(1e-12)).clamp(0., 1.);
        (t, p.distance((self.a.point + edge * t).normalize()))
    }
}

// Lake and segment IDs share the same sparse grid.
pub(crate) const LAKE: u32 = 1 << 31;
pub(crate) struct Channels {
    pub branches: Vec<crate::Branch>,
    pub lakes: Vec<crate::Lake>,
    pub network: RiverNetwork,
    pub segments: Vec<Segment>,
    pub pages: Vec<u32>,
    pub offsets: Vec<u32>,
    pub indices: Vec<u32>,
}

pub(crate) type Bake = OnceLock<Channels>;

struct Cache {
    live: Vec<(World, Weak<Bake>)>,
    // Bridge sequential World::mesh, World::sampler and Rivers::new calls.
    last: Option<Arc<Bake>>,
}

pub(crate) fn shared(world: World) -> Arc<Bake> {
    shared_with(world, || Channels::new(world))
}
pub(crate) fn shared_with(world: World, build: impl FnOnce() -> Channels) -> Arc<Bake> {
    let bake = reserve(world);
    // Never hold the cache lock while constructing drainage.
    bake.get_or_init(build);
    bake
}

// A pending renderer owns its cell before the next planet can evict it.
// Reserving an unbuilt recipe never runs generation on the calling thread.
pub(crate) fn reserve(world: World) -> Arc<Bake> {
    static CACHE: Mutex<Cache> = Mutex::new(Cache {
        live: Vec::new(),
        last: None,
    });
    {
        let mut cache = CACHE.lock().unwrap();
        cache.live.retain(|(_, weak)| weak.strong_count() != 0);
        let found = cache
            .live
            .iter()
            .find_map(|(w, weak)| w.same_surface(&world).then(|| weak.upgrade()).flatten());
        let bake = found.unwrap_or_else(|| {
            let cell = Arc::new(OnceLock::new());
            cache.live.push((world, Arc::downgrade(&cell)));
            cell
        });
        cache.last = Some(bake.clone());
        bake
    }
}

fn cell(p: Vec3) -> (usize, usize) {
    address(coord(p))
}
fn coord(p: Vec3) -> UVec3 {
    ((p + 1.) * ((SIDE * BLOCK) as f32 * 0.5))
        .as_uvec3()
        .min(UVec3::splat((SIDE * BLOCK - 1) as u32))
}
fn address(cell: UVec3) -> (usize, usize) {
    let [x, y, z] = cell.to_array().map(|n| n as usize);
    (
        x / BLOCK + SIDE * (y / BLOCK + SIDE * (z / BLOCK)),
        x % BLOCK + BLOCK * (y % BLOCK + BLOCK * (z % BLOCK)),
    )
}

impl Channels {
    pub(crate) fn paths(&self) -> impl Iterator<Item = &[Segment]> {
        let (main, arms) = self.segments.split_at(self.network.reaches().len() * STEPS);
        main.chunks(STEPS)
            .chain(arms.chunks(crate::branches::BRANCH_STEPS))
    }
    pub(crate) fn path(&self, i: usize) -> Option<&[Segment]> {
        let n = self.network.reaches().len();
        let (start, len) = if i < n {
            (i * STEPS, STEPS)
        } else {
            let k = i - n;
            self.branches.get(k)?;
            let width = crate::branches::BRANCH_STEPS;
            (n * STEPS + k * width, width)
        };
        self.segments.get(start..start + len)
    }

    pub(crate) fn new(world: World) -> Self {
        if world.profile.water.runoff <= 0. {
            return Self {
                network: RiverNetwork::empty(),
                lakes: Vec::new(),
                branches: Vec::new(),
                segments: Vec::new(),
                pages: Vec::new(),
                offsets: Vec::new(),
                indices: Vec::new(),
            };
        }
        let terrain = world.raw_sampler(Body::Planet);
        let (network, closed) = RiverNetwork::drain(world);
        let reaches = network.reaches();
        let radius = world.profile.physics.radius();
        let mut sources = vec![true; reaches.len()];
        for r in reaches {
            if let Some(j) = r.downstream {
                sources[j] = false;
            }
        }
        let mut ground = Vec::with_capacity(reaches.len() * STEPS);
        let mut segments = Vec::<Segment>::with_capacity(reaches.len() * STEPS);
        // Work inland from sea level. Tributaries copy the exact cross section
        // and downstream travel time at the join, including on filled flats.
        for (i, r) in reaches.iter().enumerate() {
            let width = 0.5 * r.width_m / radius;
            let a = if sources[i] {
                r.start
            } else {
                (r.start + r.end).normalize()
            };
            let b = r.end;
            let mut tail = Section {
                point: b,
                width,
                level: 0.,
                bank_span: width * 2.5,
            };
            let mut travel = 0.;
            if let Some(j) = r.downstream {
                let next = &segments[(j + 1) * STEPS - 1];
                tail = next.a;
                travel = next.travel + next.a.point.distance(next.b.point) / reaches[j].speed_m_s;
            }
            let c = tail.point;
            let end_width = tail.width;
            let side = a.cross(c).normalize_or_zero();
            // Probe both banks and keep the bend inside the valley. One
            // control point per reach prevents zigzags between local minima.
            let mid = (a + 2. * b + c).normalize();
            let span = a.distance(c) * 0.14;
            let (bend, confinement) = valley(&terrain, mid, side, span);
            let control = (b + side * (2. * bend)).normalize();
            let start_width = if sources[i] {
                0.
            } else {
                width * (1.15 - 0.48 * confinement)
            };
            for n in (0..STEPS).rev() {
                let t = n as f32 / STEPS as f32;
                let point = if n == 0 {
                    a
                } else {
                    a.lerp(control, t).lerp(control.lerp(c, t), t).normalize()
                };
                let w = if sources[i] {
                    (3. * t).min(1.) * width.lerp(end_width, t * t * (3. - 2. * t))
                } else {
                    start_width.lerp(end_width, t * t * (3. - 2. * t))
                };
                // Start below the original ground. Resolve depressions by
                // cutting spillways downstream, never by lifting tributaries.
                let h = terrain.sample(point).x.max(0.);
                let level = (h - w * 0.22).max(h.min(0.00002));
                let head = Section {
                    point,
                    width: w,
                    level,
                    bank_span: 0.,
                };
                ground.push(h);
                segments.push(Segment {
                    a: head,
                    b: tail,
                    travel,
                });
                travel += point.distance(tail.point) / r.speed_m_s;
                tail = head;
            }
        }
        // Locate the first ocean crossing before propagating the profile.
        // Move an offshore knot back onto the sill. Shared junctions must
        // stay fixed, so use the last inland knot there instead.
        for (i, reach) in reaches.iter().enumerate() {
            for k in (0..STEPS).rev() {
                let id = i * STEPS + k;
                let s = &segments[id];
                if ground[id] == 0. {
                    continue;
                }
                let end = if k > 0 {
                    ground[id - 1]
                } else {
                    terrain.sample(s.b.point).x
                };
                let mut dry = s.a.point;
                let mut wet = s.b.point;
                // Check interior points too, since both ends may be on land
                // on opposite sides of a small inlet.
                let mut crossed = end <= 0.;
                if ground[id].min(end) < 0.004 {
                    for t in [0.25, 0.5, 0.75] {
                        let p = s.a.point.lerp(s.b.point, t).normalize();
                        if terrain.sample(p).x <= 0. {
                            wet = p;
                            crossed = true;
                            break;
                        }
                        dry = p;
                    }
                }
                if !crossed {
                    continue;
                }
                for _ in 0..14 {
                    let mid = (dry + wet).normalize();
                    if terrain.sample(mid).x > 0. {
                        dry = mid;
                    } else {
                        wet = mid;
                    }
                }
                if (k == 0 && reach.downstream.is_some()) || dry.distance(s.a.point) < 1e-5 {
                    if k + 1 < STEPS && dry.distance(s.b.point) > 1e-5 {
                        segments[id].a.point = dry;
                        ground[id] = 0.;
                    }
                    segments[id].a.level = 0.;
                } else {
                    segments[id].b.point = dry;
                    if k > 0 {
                        segments[id - 1].a.point = dry;
                        segments[id - 1].a.level = 0.;
                        ground[id - 1] = 0.;
                    }
                }
                break;
            }
        }
        // Segment groups and their individual samples are stored mouth first.
        // Propagate the lowest incoming level through each confluence.
        let downstream = |id: usize| {
            if id.is_multiple_of(STEPS) {
                reaches[id / STEPS].downstream.map(|j| (j + 1) * STEPS - 1)
            } else {
                Some(id - 1)
            }
        };
        for id in (0..segments.len()).rev() {
            if let Some(j) = downstream(id) {
                segments[j].a.level = segments[j].a.level.min(segments[id].a.level);
            }
        }
        let lakes = crate::lakes::retain(
            &terrain,
            reaches,
            &mut segments,
            &ground,
            downstream,
            closed,
        );
        // Broaden the valley where a spillway cuts deeply through a ridge.
        // Limit the footprint to avoid excavating an entire adjacent basin.
        for (s, h) in segments.iter_mut().zip(ground) {
            let cut = (h - s.a.level).max(0.);
            s.a.bank_span = (2.5 * s.a.width + cut * 1.35).min(0.005);
        }
        for id in 0..segments.len() {
            if let Some(j) = downstream(id) {
                segments[id].b = segments[j].a;
            }
        }
        crate::branches::cascades(&terrain, reaches, &mut segments, &lakes);
        let branches = crate::branches::generate(&terrain, reaches, &mut segments, &lakes);
        segments.shrink_to_fit();
        Self::index(network, lakes, branches, segments)
    }

    pub(crate) fn index(
        network: RiverNetwork,
        lakes: Vec<crate::Lake>,
        branches: Vec<crate::Branch>,
        segments: Vec<Segment>,
    ) -> Self {
        let mut pages = vec![u32::MAX; GRID];
        let mut bins = Vec::<Vec<u32>>::new();
        let mut insert = |id: u32, lo: UVec3, hi: UVec3| {
            for z in lo.z..=hi.z {
                for y in lo.y..=hi.y {
                    for x in lo.x..=hi.x {
                        let (page, sub) = address(UVec3::new(x, y, z));
                        if pages[page] == u32::MAX {
                            pages[page] = bins.len() as u32;
                            bins.resize_with(bins.len() + CELLS, Vec::new);
                        }
                        bins[pages[page] as usize + sub].push(id);
                    }
                }
            }
        };
        for (id, s) in segments.iter().enumerate() {
            let extent = (s.a.width + s.a.bank_span)
                .max(s.b.width + s.b.bank_span)
                .max(s.a.width.max(s.b.width) + 0.001)
                + 0.00004;
            let lo = coord(s.a.point.min(s.b.point) - extent);
            let hi = coord(s.a.point.max(s.b.point) + extent);
            insert(id as u32, lo, hi);
        }
        for (id, lake) in lakes.iter().enumerate() {
            insert(
                LAKE | id as u32,
                coord(*lake.center - (lake.extent + crate::lakes::COLLAR)),
                coord(*lake.center + (lake.extent + crate::lakes::COLLAR)),
            );
        }
        let mut offsets = Vec::with_capacity(bins.len() + 1);
        let mut indices = Vec::new();
        for bin in bins {
            offsets.push(indices.len() as u32);
            indices.extend(bin);
        }
        offsets.push(indices.len() as u32);
        indices.shrink_to_fit();
        Self {
            network,
            branches,
            lakes,
            segments,
            pages,
            offsets,
            indices,
        }
    }

    // Query the whole footprint, including grid boundaries. A capsule of
    // maximum local half-width encloses the taper even at confluences.
    pub(crate) fn intersects_footprint(&self, p: Vec3, radius: f32) -> bool {
        let lo = coord(p - radius);
        let hi = coord(p + radius);
        for z in lo.z..=hi.z {
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    let (page, sub) = address(UVec3::new(x, y, z));
                    let base = self.pages[page];
                    if base == u32::MAX {
                        continue;
                    }
                    let bin = base as usize + sub;
                    let ids =
                        &self.indices[self.offsets[bin] as usize..self.offsets[bin + 1] as usize];
                    for &id in ids {
                        if id & LAKE != 0 {
                            if self.lakes[(id ^ LAKE) as usize].overlaps(p, radius) {
                                return true;
                            }
                            continue;
                        }
                        let s = &self.segments[id as usize];
                        let edge = s.b.point - s.a.point;
                        let t = ((p - s.a.point).dot(edge) / edge.length_squared().max(1e-12))
                            .clamp(0., 1.);
                        let nearest = (s.a.point + edge * t).normalize();
                        let reach = radius + s.a.width.max(s.b.width);
                        if nearest.distance_squared(p) <= reach * reach {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    // Bake openings in the shallow shoreline at river crossings. The
    // renderer interpolates this weight, with no per-pixel segment lookup.
    pub(crate) fn shore_opening(&self, p: Vec3) -> f32 {
        let (page, sub) = cell(p);
        let base = self.pages[page];
        if base == u32::MAX {
            return 0.;
        }
        let bin = base as usize + sub;
        let mut opening = 0f32;
        for &id in &self.indices[self.offsets[bin] as usize..self.offsets[bin + 1] as usize] {
            if id & LAKE != 0 {
                continue;
            }
            let s = &self.segments[id as usize];
            let (t, dist) = s.nearest(p);
            let width = s.a.width.lerp(s.b.width, t);
            opening = opening.max((width + 0.00045 - dist) / 0.00045);
        }
        opening.min(1.)
    }

    // Safety queries include every overlapping current, even when a lake
    // or another reach supplies the visible waterline.
    pub(crate) fn hazardous(&self, p: Vec3, crossing: Option<usize>) -> bool {
        if self.segments.is_empty() {
            return false;
        }
        let (page, sub) = cell(p);
        let base = self.pages[page];
        if base == u32::MAX {
            return false;
        }
        let bin = base as usize + sub;
        self.indices[self.offsets[bin] as usize..self.offsets[bin + 1] as usize]
            .iter()
            .any(|&id| {
                if id & LAKE != 0 {
                    return false;
                }
                let i = id as usize;
                let s = &self.segments[i];
                let other = crossing.is_some_and(|channel| {
                    let main = self.network.reaches().len();
                    let path = if i < main * STEPS {
                        i / STEPS
                    } else {
                        main + (i - main * STEPS) / crate::branches::BRANCH_STEPS
                    };
                    path != channel
                });
                if !other && s.grade() < 0.13 {
                    return false;
                }
                let (t, d) = s.nearest(p);
                d <= s.a.width.lerp(s.b.width, t)
            })
    }

    // Return the signed bed elevation and water depth. The terrain follows the bed
    // while the ribbon and site radius follow the local waterline.
    pub fn carve(&self, p: Vec3, ground: f32) -> (f32, f32) {
        let (bed, depth, _) = self.locate(p, ground);
        (bed, depth)
    }

    pub(crate) fn locate(&self, p: Vec3, ground: f32) -> (f32, f32, Option<u32>) {
        if ground <= 0. || self.segments.is_empty() {
            return (ground, (-ground).max(0.), None);
        }
        let (page, sub) = cell(p);
        let base = self.pages[page];
        if base == u32::MAX {
            return (ground, 0., None);
        }
        let bin = base as usize + sub;
        let mut best = f32::INFINITY;
        let mut result = (ground, 0.);
        let mut closest = None;
        for &id in &self.indices[self.offsets[bin] as usize..self.offsets[bin + 1] as usize] {
            if id & LAKE != 0 {
                let lake = &self.lakes[(id ^ LAKE) as usize];
                let f = lake.fraction(p);
                if f.is_finite() {
                    // Shape a shallow shelf on both sides of the traced
                    // contour. Preserve the river cut through the sill.
                    let distance = if f < 0.001 {
                        -crate::lakes::COLLAR
                    } else {
                        (f - 1.) * p.distance(*lake.center) / f
                    };
                    let t = (distance.abs() / crate::lakes::COLLAR).min(1.);
                    let shore = (lake.level + distance * 0.32).lerp(ground, t * t * (3. - 2. * t));
                    if f < 1. {
                        let mut bed = shore.min(lake.level - 0.00012 * (1. - f * f));
                        if result.1 > 0. {
                            bed = bed.min(result.0);
                        }
                        return (bed, lake.level - bed, Some(id));
                    }
                    if t < 1. && result.1 == 0. {
                        result.0 = if best.is_finite() {
                            result.0.min(shore)
                        } else {
                            shore
                        };
                    }
                }
                continue;
            }
            let s = &self.segments[id as usize];
            let (t, dist) = s.nearest(p);
            let width = s.a.width.lerp(s.b.width, t);
            let span = s.a.bank_span.lerp(s.b.bank_span, t);
            // On water prefer the nearest normalized centerline, so a
            // broad receiving reach cannot swallow a narrow waterfall.
            if width <= 0. || dist >= width + span {
                continue;
            }
            let score = if dist < width {
                dist / width - 1.
            } else {
                dist - width
            };
            if score >= best {
                continue;
            }
            best = score;
            closest = Some(id);
            let level = s.a.level.lerp(s.b.level, t);
            let x = dist / width;
            result = if x <= 1. {
                // Undercut the lip of a cascade to keep terrain triangles
                // from bridging the short falling sheet.
                let drop = (s.a.level - s.b.level - 0.55 * s.a.point.distance(s.b.point)).max(0.);
                let depth = (width * 0.24 + 0.40 * drop) * (1. - x * x);
                let bed = (level - depth).min(ground);
                (bed, level - bed)
            } else {
                let u = (dist - width) / span;
                let bank = level + 0.48 * (dist - width);
                (bank.lerp(ground, u * u * (3. - 2. * u)), 0.)
            };
        }
        (result.0, result.1, closest)
    }
}

fn valley(terrain: &SurfaceSampler, mid: Vec3, side: Vec3, span: f32) -> (f32, f32) {
    let height = |x: f32| terrain.sample((mid + side * x).normalize()).x;
    let center = height(0.);
    let left = height(-span);
    let right = height(span);
    let confinement = (((left + right) * 0.5 - center) / span.max(1e-6)).clamp(0., 1.);
    let mut best = center;
    let mut bend = 0.;
    for (offset, h) in [
        (-span, left),
        (span, right),
        (-span * 0.5, height(-span * 0.5)),
        (span * 0.5, height(span * 0.5)),
    ] {
        let cost = h + 0.08 * offset.abs();
        if h > 0. && cost < best {
            best = cost;
            bend = offset;
        }
    }
    (bend * (1. - 0.8 * confinement), confinement)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotone_profiles_join_and_follow_terrain() {
        let world = World::default();
        let bake = shared(world);
        let map = bake.get().unwrap();
        let raw = world.raw_sampler(Body::Planet);
        let mut lifted = Vec::new();
        let mut moved = 0;
        for (i, reach) in map.network.reaches().iter().enumerate() {
            let chain = &map.segments[i * STEPS..(i + 1) * STEPS];
            if let Some(j) = reach.downstream {
                let join = map.segments[(j + 1) * STEPS - 1].a;
                assert_eq!(chain[0].b.point, join.point);
                assert_eq!(chain[0].b.level, join.level);
                assert_eq!(chain[0].b.width, join.width);
            } else {
                assert_eq!(chain[0].b.level, 0.);
            }
            for s in chain {
                assert!(s.a.level >= s.b.level && s.b.level >= 0.);
                let h = raw.sample(s.a.point).x;
                if h > 0. {
                    if s.a.level > h {
                        assert!(
                            map.lakes
                                .iter()
                                .any(|l| l.fraction(s.a.point) <= 1. && l.level == s.a.level),
                            "channel above dry ground at {i}"
                        );
                    }
                    lifted.push((s.a.level - h) * world.profile.physics.radius_m);
                }
            }
            let a = chain.last().unwrap().a.point;
            let c = chain[0].b.point;
            let old = (a * 0.36 + reach.end * 0.48 + c * 0.16).normalize();
            if old.distance(chain[2].a.point) > 1e-5 {
                moved += 1;
            }
        }
        assert!(moved > 100);
        eprintln!(
            "lakes {} lifted {}",
            map.lakes.len(),
            lifted.iter().filter(|&&h| h > 0.).count()
        );
        assert!(!map.lakes.is_empty());
        lifted.sort_by(f32::total_cmp);
        let n = lifted.len();
        eprintln!(
            "{moved} bends moved, water minus terrain p10/50/90/99/max {:?}",
            [
                lifted[n / 10],
                lifted[n / 2],
                lifted[n * 9 / 10],
                lifted[n * 99 / 100],
                lifted[n - 1]
            ]
        );
    }

    #[test]
    fn footprints_reach_narrow_rivers_from_dry_ground() {
        let world = World::default();
        let sampler = world.sampler(Body::Planet);
        let bake = shared(world);
        let mut banks = 0;
        for s in &bake.get().unwrap().segments {
            if s.a.width.max(s.b.width) >= 0.00015 || s.a.level < 0.002 {
                continue;
            }
            let Some(side) = s.a.point.cross(s.b.point).try_normalize() else {
                continue;
            };
            let mid = (s.a.point + s.b.point).normalize();
            let d = Dir3::new(mid + side * 0.00035).unwrap();
            if sampler.site(d).depth == 0. && !sampler.overlaps_river(d, 0.) {
                assert!(sampler.overlaps_river(d, 0.0004));
                banks += 1;
            }
        }
        assert!(banks > 10);
        assert!(!world.sampler(Body::Moon).overlaps_river(Dir3::Z, 0.01));
    }

    #[test]
    fn cached_carving_matches_water_and_banks() {
        let world = World::default();
        let sampler = world.sampler(Body::Planet);
        let raw = world.raw_sampler(Body::Planet);
        let mut tinted = world;
        tinted.profile.sky = 0x00ffff;
        let other = tinted.sampler(Body::Planet);
        assert!(std::ptr::eq(
            sampler.rivers().unwrap(),
            other.rivers().unwrap()
        ));
        let bake = shared(world);
        let map = bake.get().unwrap();
        assert_eq!(sampler.river_path(usize::MAX).count(), 0);
        for (i, r) in map.network.reaches().iter().enumerate() {
            let path = sampler.river_path(i);
            assert_eq!(path.count(), STEPS + 1);
            if let Some(j) = r.downstream {
                assert_eq!(sampler.river_path(i).last(), sampler.river_path(j).next());
            }
        }
        let mut checked = 0;
        for s in &map.segments {
            let p = (s.a.point + s.b.point).normalize();
            let width = (s.a.width + s.b.width) * 0.5;
            let level = (s.a.level + s.b.level) * 0.5;
            if width < 0.0001 || level < 0.002 || raw.sample(p).x <= 0. {
                continue;
            }
            let site = sampler.site(Dir3::new(p).unwrap());
            assert!(site.depth > 0.);
            assert!((site.elevation - sampler.sample(p).x).abs() < 1e-6);
            let side = s.a.point.cross(s.b.point).normalize();
            let bank = sampler.site(Dir3::new(p + side * width * 1.5).unwrap());
            if (site.depth - width * 0.24).abs() < 1e-6
                && (site.radius() - 1. - level).abs() < 1e-6
                && bank.depth == 0.
                && bank.elevation > level
            {
                checked += 1;
            }
        }
        assert!(checked > 100);
        let visible = sampler.mesh(96);
        let bed = sampler.bed_mesh(96);
        let positions = |mesh: &Mesh| {
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()
                .to_vec()
        };
        let mut submerged = 0;
        for (a, b) in positions(&visible).into_iter().zip(positions(&bed)) {
            let (a, b) = (Vec3::from(a), Vec3::from(b));
            let site = sampler.site(Dir3::new(a).unwrap());
            assert!((1. + site.elevation.max(0.) - a.length()).abs() < 2e-5);
            assert!((1. + site.elevation - b.length()).abs() < 2e-5);
            if site.elevation > 0. && site.depth > 0.00001 {
                submerged += 1;
            }
        }
        assert!(submerged > 10);
        let mut dry = world;
        dry.profile.water.runoff = 0.;
        assert!(dry.sampler(Body::Planet).rivers().is_none());
        assert!(world.sampler(Body::Moon).rivers().is_none());
    }
}
