//! Static, river-fed basins. All coordinates and elevations are in planet radii.
use crate::{
    SurfaceSampler,
    channels::{STEPS, Segment},
    rivers::Reach,
};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub(crate) const SPOKES: usize = 96;
pub(crate) const COLLAR: f32 = 0.00065;
const STEP: f32 = 0.0005;
const SAMPLES: usize = 16;

/// A retained pool on the drainage graph. The rim is ordered counterclockwise
/// when seen from outside the planet. The outlet leads into the spillway.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Lake {
    /// Interior point on the river path.
    pub center: Dir3,
    /// Constant water elevation above mean sea level, in nominal radii.
    pub level: f32,
    /// True when this is an inland sink with no downstream spillway.
    pub terminal: bool,
    /// First downstream intersection with the rim, or center for a terminal pool.
    pub outlet: Dir3,
    /// Outlet reach, or a representative inflow for a terminal pool.
    pub spillway: usize,
    /// First receiving pool along the spillway, indexed into SurfaceSampler::lakes.
    pub downstream: Option<usize>,
    rim: Box<[Vec3]>,
    pub(crate) extent: f32,
}

impl Lake {
    /// Body-local unit directions around the waterline.
    pub fn shoreline(&self) -> &[Vec3] {
        &self.rim
    }

    // Radial fraction in the triangle fan, in the tangent plane at the center.
    // The same linear edges are used by the render mesh and footprint queries.
    pub(crate) fn fraction(&self, p: Vec3) -> f32 {
        let c = *self.center;
        if p.distance_squared(c) > (self.extent + COLLAR).powi(2) {
            return f32::INFINITY;
        }
        let (u, v) = c.any_orthonormal_pair();
        let d = p - c;
        let theta = d.dot(v).atan2(d.dot(u)).rem_euclid(TAU);
        let i = (theta * (SPOKES as f32 / TAU)) as usize % SPOKES;
        let a = self.rim[i] - c;
        let b = self.rim[(i + 1) % SPOKES] - c;
        d.cross(b - a).dot(c) / a.cross(b).dot(c)
    }

    pub(crate) fn overlaps(&self, p: Vec3, r: f32) -> bool {
        if p.distance_squared(*self.center) > (self.extent + r).powi(2) {
            return false;
        }
        if self.fraction(p) <= 1. {
            return true;
        }
        let mut a = self.rim[SPOKES - 1];
        for &b in &self.rim {
            let edge = b - a;
            let t = ((p - a).dot(edge) / edge.length_squared()).clamp(0., 1.);
            if p.distance_squared(a.lerp(b, t).normalize()) <= r * r {
                return true;
            }
            a = b;
        }
        false
    }
}

// Only retain a depression if terrain rises on every spoke. Sample the
// enclosing sill, then trace its inner contour. The lowest sampled ridge
// and Priority-Flood head both bound the level. Leave freeboard for the cut.
pub(crate) fn basin(
    terrain: &SurfaceSampler,
    c: Vec3,
    floor: f32,
    ceiling: f32,
    width: f32,
) -> Option<Lake> {
    let (u, v) = c.any_orthonormal_pair();
    let mut level = ceiling.min(floor + 0.0012);
    let mut profiles = [[0.; SAMPLES]; SPOKES];
    let directions: [Vec3; SPOKES] = std::array::from_fn(|i| {
        let (sin, cos) = (TAU * i as f32 / SPOKES as f32).sin_cos();
        u * cos + v * sin
    });
    for (row, dir) in profiles.iter_mut().zip(directions) {
        let mut crest = floor;
        for (k, h) in row.iter_mut().enumerate() {
            *h = terrain
                .sample((c + dir * (STEP * (k + 1) as f32)).normalize())
                .x;
            if *h <= 0. {
                break;
            }
            crest = crest.max(*h);
            if crest >= level {
                break;
            }
        }
        level = level.min(crest);
        if level - floor < 0.00015 {
            return None;
        }
    }
    level = floor + (level - floor) * 0.88;
    let mut rim = [c; SPOKES];
    let mut radii = [0.; SPOKES];
    let mut extent = 0f32;
    for ((edge, row), dir) in radii.iter_mut().zip(profiles).zip(directions) {
        let k = row.iter().position(|&h| h >= level)?;
        let mut lo = STEP * k as f32;
        let mut hi = lo + STEP;
        for _ in 0..5 {
            let mid = (lo + hi) * 0.5;
            if terrain.sample((c + dir * mid).normalize()).x < level {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        *edge = hi;
    }
    // A spoke can skip a narrow saddle. Smooth the contour periodically
    // before carving its shoreline so a single outlier cannot form a spike.
    for _ in 0..10 {
        radii = std::array::from_fn(|i| {
            let before = radii[(i + SPOKES - 1) % SPOKES];
            let after = radii[(i + 1) % SPOKES];
            0.5 * radii[i] + 0.25 * (before + after)
        });
    }
    for ((p, dir), r) in rim.iter_mut().zip(directions).zip(radii) {
        *p = (c + dir * r).normalize();
        extent = extent.max(r);
        if terrain.sample(*p).x <= 0. {
            return None;
        }
    }
    if radii.iter().sum::<f32>() / (SPOKES as f32) < (width * 2.4).max(0.0013) {
        return None;
    }
    let center = Dir3::new(c).ok()?;
    Some(Lake {
        center,
        level,
        outlet: center,
        terminal: false,
        spillway: 0,
        downstream: None,
        rim: Box::new(rim),
        extent,
    })
}

pub(crate) fn retain(
    terrain: &SurfaceSampler,
    reaches: &[Reach],
    segments: &mut [Segment],
    ground: &[f32],
    downstream: impl Fn(usize) -> Option<usize>,
    mut lakes: Vec<Lake>,
) -> Vec<Lake> {
    let mut pool = vec![usize::MAX; segments.len()];
    let mut receiver = vec![None; segments.len()];
    if !lakes.is_empty() {
        for i in 0..segments.len() {
            if let Some(j) = downstream(i) {
                segments[i].a.level = segments[i].a.level.max(segments[j].a.level);
            } else if let Some((id, lake)) = lakes
                .iter()
                .enumerate()
                .find(|(_, l)| l.center.distance_squared(segments[i].b.point) < 1e-10)
            {
                receiver[i] = Some(id);
                segments[i].b.level = lake.level;
                segments[i].a.level = lake.level;
                if lake.fraction(segments[i].a.point) <= 1. {
                    pool[i] = id;
                }
            }
        }
    }
    // Bound each rise by the lowest incoming bed, including tributaries.
    // This prevents a high sill from backing water over a distant divide.
    let mut tributaries = vec![0u8; segments.len()];
    let mut incoming = vec![f32::INFINITY; segments.len()];
    for i in (0..segments.len()).rev() {
        if let Some(j) = downstream(i) {
            tributaries[j] += 1;
            incoming[j] = incoming[j].min(ground[i]).min(incoming[i]);
        }
    }
    // A low knot followed by an excavated flat is a candidate. Examine the
    // outlet first so upstream pools can never lower a downstream sill.
    for i in 0..segments.len() {
        let Some(j) = downstream(i) else { continue };
        let s = segments[i].a;
        let reach = &reaches[i / STEPS];
        if s.width < 0.00018
            || ground[i] < 0.0005
            || reach.head.min(incoming[i]) < ground[i] + 0.00015
            || ground[j] <= ground[i]
            || segments[j].a.level != s.level
            || ground[i] - s.level > s.width * 0.23
            || lakes
                .iter()
                .any(|l| s.point.distance(*l.center) < l.extent + 0.002)
        {
            continue;
        }
        let Some(mut lake) = basin(
            terrain,
            s.point,
            ground[i],
            reach.head.min(incoming[i]),
            s.width,
        ) else {
            continue;
        };
        if lakes
            .iter()
            .any(|l| s.point.distance(*l.center) < l.extent + lake.extent + 0.002)
        {
            continue;
        }
        // Locate the spillway on the curved path, including crossings of
        // reach boundaries. Reject outlets into the sea or another pool.
        let mut last = i;
        let mut junction = false;
        while let Some(next) = downstream(last) {
            // Another branch entering between the center and the sill
            // has its own catchment minimum. Leave these complex flats
            // as river confluences rather than impounding either branch.
            if tributaries[next] > 1 {
                junction = true;
                break;
            }
            if lake.fraction(segments[next].a.point) > 1. {
                break;
            }
            last = next;
        }
        if junction {
            continue;
        }
        let Some(exit) = downstream(last) else {
            continue;
        };
        let mut a = segments[last].a.point;
        let mut b = segments[exit].a.point;
        if lake.level <= s.level
            || ground[exit] < lake.level
            || segments[exit].a.level != s.level
            || (downstream(exit).is_none() && segments[exit].b.level > 0.)
        {
            continue;
        }
        for _ in 0..12 {
            let mid = (a + b).normalize();
            if lake.fraction(mid) <= 1. {
                a = mid;
            } else {
                b = mid;
            }
        }
        lake.outlet = Dir3::new_unchecked(a);
        lake.spillway = last / STEPS;
        let mut k = i;
        loop {
            segments[k].a.level = lake.level;
            if k != exit {
                pool[k] = lakes.len();
            }
            if k == exit {
                break;
            }
            k = downstream(k).unwrap();
        }
        lakes.push(lake);
    }
    // Backwater extends only to the first higher upstream knot. Keep every
    // incoming channel at least as high as its receiving water.
    for i in 0..segments.len() {
        if let Some(j) = downstream(i) {
            // Land each inlet at the waterline before it crosses the rim.
            // Otherwise a sloping ribbon projects above the standing water.
            if let Some(lake) = lakes.get(pool[j]) {
                segments[i].a.level = lake.level;
                if lake.fraction(segments[i].a.point) <= 1. {
                    pool[i] = pool[j];
                }
            } else {
                segments[i].a.level = segments[i].a.level.max(segments[j].a.level);
            }
        }
    }
    // Propagate the nearest receiving basin along all intervening
    // reaches. The segment order guarantees a downstream-first traversal.

    for i in 0..segments.len() {
        let next = downstream(i).and_then(|j| receiver[j]).or(receiver[i]);
        if pool[i] != usize::MAX {
            let id = pool[i];
            if next != Some(id) {
                lakes[id].downstream = next;
            }
            receiver[i] = Some(id);
        } else {
            receiver[i] = next;
        }
    }
    lakes
}

#[cfg(test)]
mod tests {
    use crate::{Body, World, channels::shared};
    use bevy::prelude::Dir3;

    #[test]
    fn standing_water_matches_the_sampler_and_drains_through_the_rim() {
        for seed in [42, 7, 191] {
            let world = World {
                seed,
                ..World::default()
            };
            let sampler = world.sampler(Body::Planet);
            let bake = shared(world);
            let map = bake.get().unwrap();
            assert!(!sampler.lakes().is_empty());
            for s in &map.segments {
                assert!(s.a.level >= s.b.level);
            }
            for (i, lake) in sampler.lakes().iter().enumerate() {
                assert!(lake.level > 0.);
                for &rim in lake.shoreline() {
                    let p = Dir3::new(*lake.center + rim).unwrap();
                    assert!(sampler.overlaps_river(p, 0.));
                    let site = sampler.site(p);
                    assert!(
                        site.depth > 0. && (site.elevation + site.depth - lake.level).abs() < 1e-6
                    );
                }
                for p in [lake.center, lake.outlet] {
                    let site = sampler.site(p);
                    assert!(
                        site.depth > 0. && (site.elevation + site.depth - lake.level).abs() < 1e-6,
                        "seed {seed}, lake {i}, {site:?}"
                    );
                }
                assert!((lake.fraction(*lake.outlet) - 1.).abs() < 0.01);
                let path = sampler.river_path(lake.spillway).collect::<Vec<_>>();
                assert!(
                    path.windows(2).any(|s| {
                        let a = *s[0].direction;
                        let e = *s[1].direction - a;
                        let d = *lake.outlet - a;
                        let t = d.dot(e) / e.length_squared();
                        (0.0..=1.).contains(&t)
                            && (a + t * e).normalize().distance(*lake.outlet) < 1e-6
                            && s[0].level == lake.level
                            && s[1].level == lake.level
                    }),
                    "seed {seed}, lake {i} detached spillway"
                );
            }
        }
    }

    #[test]
    fn oceanless_rivers_drain_into_closed_basins() {
        let world = World {
            sea_level: -0.05,
            ..World::default()
        };
        let sampler = world.sampler(Body::Planet);
        let bake = shared(world);
        let map = bake.get().unwrap();
        let count = map.lakes.iter().filter(|l| l.terminal).count();
        eprintln!("closed basins {count}");
        assert!(count > 0);
        for (i, r) in map.network.reaches().iter().enumerate() {
            if r.downstream.is_none() {
                let outlet = sampler.river_path(i).last().unwrap();
                assert!(outlet.level > 0.);
                let site = sampler.site(outlet.direction);
                assert!(site.depth > 0. && (site.radius() - 1. - outlet.level).abs() < 1e-6);
            }
        }
        for (i, s) in map.segments.iter().enumerate() {
            assert!(
                s.a.level >= s.b.level,
                "uphill {i} {} -> {}",
                s.a.level,
                s.b.level
            );
        }
    }

    #[test]
    fn dry_worlds_have_no_pools() {
        let mut world = World::default();
        world.profile.water.runoff = 0.;
        for body in [Body::Planet, Body::Moon] {
            assert!(world.sampler(body).lakes().is_empty());
        }
    }
}
