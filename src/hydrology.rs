//! Local, camera-independent gameplay queries against generated water.
use crate::{
    Branch, Deformation, SurfaceProbe, SurfaceSampler, SurfaceSite,
    channels::{LAKE, STEPS, Segment},
};
use bevy::prelude::*;

/// Indices refer to the sampler's immutable arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterKind {
    /// Includes the exposed seabed of dry moons.
    Dry,
    /// Mean sea surface.
    Ocean,
    /// Standing water, indexed into the lake list.
    Lake(usize),
    /// Main channel, indexed into the reach list.
    River(usize),
    /// Secondary channel, indexed into the branch list.
    Branch(usize),
}

/// Local depth and current at generation time, in physical units.
#[derive(Clone, Copy, Debug)]
pub struct WaterInfo {
    /// Water body at this position.
    pub kind: WaterKind,
    /// Vertical clearance to the bed in meters.
    pub depth_m: f32,
    /// Local channel width in meters. Open water has no channel width.
    pub width_m: Option<f32>,
    /// Downstream grade, measured as fall over horizontal distance.
    pub grade: f32,
    /// Generated mean reach speed. Standing water and ocean report zero.
    pub speed_m_s: f32,
}

/// A sampled cross section with dry approach points on both banks.
/// Values are independent of terrain refinement.
#[derive(Debug, Clone, Copy)]
pub struct Crossing {
    /// Left and right approaches in body space.
    pub banks: [Dir3; 2],
    /// Arc distance between the approaches, in meters.
    pub span_m: f32,
    /// Deepest sample between approaches, in meters.
    pub depth_m: f32,
    /// Maximum absolute bed slope across the sampled section.
    pub slope: f32,
    /// Absolute rise over span between the two bridge supports.
    pub deck_grade: f32,
    /// Mean reach speed in meters per second.
    pub speed_m_s: f32,
}
impl Crossing {
    /// Test marching limits for this sampled ford.
    pub fn ford(&self, depth_m: f32, slope: f32, speed_m_s: f32) -> bool {
        self.depth_m <= depth_m && self.slope <= slope && self.speed_m_s <= speed_m_s
    }
    /// Test span and approach height difference for a bridge.
    pub fn bridge(&self, span_m: f32, grade: f32) -> bool {
        self.span_m <= span_m && self.deck_grade <= grade
    }
}
impl SurfaceSampler {
    fn physical_radius(&self) -> f32 {
        self.world.profile.physics.radius()
    }

    /// CPU buffer capacity for a shared drainage bake, counted once per
    /// surface recipe. Excludes terrain, render meshes and allocator overhead.
    pub fn hydrology_bytes(&self) -> usize {
        let Some(c) = self.channels.as_ref().and_then(|b| b.get()) else {
            return 0;
        };
        c.network.buffer_bytes()
            + c.segments.capacity() * size_of::<Segment>()
            + c.lakes.capacity() * size_of::<crate::Lake>()
            + c.lakes
                .iter()
                .map(|l| size_of_val(l.shoreline()))
                .sum::<usize>()
            + c.branches.capacity() * size_of::<Branch>()
            + (c.pages.capacity() + c.offsets.capacity() + c.indices.capacity()) * size_of::<u32>()
    }

    /// Braid and delta paths. A branch draws from its parent reach's flow.
    pub fn branches(&self) -> &[Branch] {
        self.channels
            .as_ref()
            .map_or(&[], |b| &b.get().unwrap().branches)
    }

    /// Borrow the original generated surface with no damage.
    pub fn surface(&self) -> SurfaceQuery<'_> {
        SurfaceQuery {
            base: self,
            layer: None,
        }
    }

    /// Classify water on the original bake.
    pub fn water_at(&self, point: Dir3) -> WaterInfo {
        self.surface().water_at(point)
    }
    /// Test local vessel clearance on the original bake.
    pub fn navigable(&self, point: Dir3, draft_m: f32, beam_m: f32) -> bool {
        self.surface().navigable(point, draft_m, beam_m)
    }
    /// Find crossing candidates on the original bake.
    pub fn crossing(&self, point: Dir3) -> Option<Crossing> {
        self.surface().crossing(point)
    }
}

/// Borrowed, camera-independent view of a body at a simulation tick.
/// Use [Deformation::surface] to include damage. Water levels and flow paths
/// remain baked. Crossings and draft checks use the current bed.
#[derive(Clone, Copy)]
pub struct SurfaceQuery<'a> {
    pub(crate) base: &'a SurfaceSampler,
    pub(crate) layer: Option<&'a Deformation>,
}

impl SurfaceQuery<'_> {
    /// Reference radius for converting distances to meters.
    pub fn physical_radius(&self) -> f32 {
        self.base.physical_radius()
    }
    /// Bed height and mean depth in fractions of the reference radius.
    pub fn site(&self, p: Dir3) -> SurfaceSite {
        self.adjust(self.base.site(p))
    }
    pub(crate) fn adjust(&self, s: SurfaceSite) -> SurfaceSite {
        self.layer
            .map_or(s, |l| l.adjust(s, self.base.has_sea_level()))
    }
    /// Fit the support plane to the current bed, independent of camera detail.
    pub fn probe(&self, p: Dir3, radius: f32) -> Option<SurfaceProbe> {
        self.base.probe_with(p, radius, |d| self.site(d))
    }

    fn water_segment(&self, p: Dir3) -> (SurfaceSite, WaterInfo, Option<&Segment>) {
        let radius = self.physical_radius();
        let mut info = WaterInfo {
            kind: WaterKind::Dry,
            depth_m: 0.,
            width_m: None,
            grade: 0.,
            speed_m_s: 0.,
        };
        let Some(map) = self.base.channels.as_ref().and_then(|b| b.get()) else {
            let site = self.site(p);
            info.depth_m = site.depth * radius;
            if info.depth_m > 0. {
                info.kind = WaterKind::Ocean;
            }
            return (site, info, None);
        };
        let (elevation, depth, id) = map.locate(*p, self.base.raw(*p).x);
        let site = self.adjust(SurfaceSite {
            direction: p,
            elevation,
            depth,
        });
        info.depth_m = site.depth * radius;
        if site.depth <= 0. {
            return (site, info, None);
        }
        let Some(id) = id else {
            info.kind = WaterKind::Ocean;
            return (site, info, None);
        };
        if id & LAKE != 0 {
            info.kind = WaterKind::Lake((id ^ LAKE) as usize);
            return (site, info, None);
        }
        let s = &map.segments[id as usize];
        let reach = id as usize / STEPS;
        let reaches = map.network.reaches();
        let parent = if let Some(offset) = (id as usize).checked_sub(reaches.len() * STEPS) {
            let j = offset / crate::branches::BRANCH_STEPS;
            info.kind = WaterKind::Branch(j);
            map.branches[j].reach
        } else {
            info.kind = WaterKind::River(reach);
            reach
        };
        info.speed_m_s = reaches[parent].speed_m_s;
        info.width_m = Some(2. * radius * s.a.width.lerp(s.b.width, s.nearest(*p).0));
        info.grade = s.grade();
        (site, info, Some(s))
    }

    /// Classify water using the same winning channel and bed as site().
    pub fn water_at(&self, point: Dir3) -> WaterInfo {
        self.water_segment(point).1
    }

    /// Local navigation clearance in meters, sampled at the center and
    /// eight points around the vessel. Excludes rapids and waterfall faces.
    pub fn navigable(&self, point: Dir3, draft_m: f32, beam_m: f32) -> bool {
        if !draft_m.is_finite() || !beam_m.is_finite() || draft_m < 0. || beam_m < 0. {
            return false;
        }
        let map = self.base.channels.as_ref().and_then(|b| b.get());
        let clear = |p| {
            let w = self.water_at(p);
            w.depth_m > 0.
                && w.depth_m >= draft_m
                && w.grade < 0.13
                && w.width_m.is_none_or(|v| v >= beam_m)
                && !map.is_some_and(|m| m.hazardous(*p, None))
        };
        if !clear(point) {
            return false;
        }
        let (a, b) = point.any_orthonormal_pair();
        let r = beam_m * 0.5 / self.physical_radius();
        r < 1.
            && (0..8).all(|k| {
                let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                clear(Dir3::new_unchecked(
                    (*point * r.cos() + r.sin() * (a * s + b * c)).normalize(),
                ))
            })
    }

    /// Find dry supports across a river near a wet point. Reject obstructions,
    /// open water, junctions and whitewater. Test the returned span and
    /// slope limits against the intended bridge or unit.
    pub fn crossing(&self, point: Dir3) -> Option<Crossing> {
        let (_, info, s) = self.water_segment(point);
        let s = s?;
        let map = self.base.channels.as_ref()?.get()?;
        let channel = match info.kind {
            WaterKind::River(i) => i,
            WaterKind::Branch(i) => map.network.reaches().len() + i,
            _ => return None,
        };
        if info.grade >= 0.13 || map.hazardous(*point, Some(channel)) {
            return None;
        }
        let t = s.nearest(*point).0;
        let center = s.a.point.lerp(s.b.point, t).normalize();
        let side = s.a.point.cross(s.b.point).try_normalize()?;
        let half = s.a.width.lerp(s.b.width, t) * 1.35;
        let radius = self.physical_radius();
        let at =
            |i: i32| Dir3::new_unchecked((center + side * half * (i as f32 / 16.)).normalize());
        let banks = [at(-16), at(16)];
        // The two directions can round to a dot product of one for
        // narrow rivers. The tangent-plane construction gives the exact arc.
        let span_m = radius * 2. * half.atan();
        let mut prev = self.site(banks[0]);
        if prev.depth > 0. || span_m <= 0. {
            return None;
        }
        let start = prev.elevation;
        let mut slope = 0f32;
        let mut depth_m = 0f32;
        for i in -15..=16 {
            let p = at(i);
            let (site, w, _) = self.water_segment(p);
            if (w.kind != WaterKind::Dry && w.kind != info.kind)
                || (i.abs() <= 10 && w.kind == WaterKind::Dry)
                || w.grade >= 0.13
                || map.hazardous(*p, Some(channel))
            {
                return None;
            }
            depth_m = depth_m.max(w.depth_m);
            slope = slope.max((site.elevation - prev.elevation).abs() * radius * 32. / span_m);
            prev = site;
        }
        if prev.depth > 0. {
            return None;
        }
        Some(Crossing {
            banks,
            span_m,
            depth_m,
            slope,
            deck_grade: (prev.elevation - start).abs() * radius / span_m,
            speed_m_s: info.speed_m_s,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, World};
    #[test]
    fn coastal_profiles_and_overlapping_rapids() {
        for runoff in [1., 0.00001] {
            let mut world = World::default();
            world.profile.water.runoff = runoff;
            let sampler = world.sampler(Body::Planet);
            let map = sampler.channels.as_ref().unwrap().get().unwrap();
            for (i, s) in map.segments.iter().enumerate() {
                let p = Dir3::new(s.a.point + s.b.point).unwrap();
                let w = sampler.water_at(p);
                assert_ne!(
                    w.kind,
                    WaterKind::Dry,
                    "dry center {i} width {:?} level {:?}",
                    s.a.width,
                    s.a.level
                );
                if w.kind == WaterKind::Ocean {
                    assert!(
                        s.a.level + s.b.level <= 2e-6,
                        "offshore {i} {:?} {:?}",
                        s.a.level,
                        s.b.level
                    );
                }
                if s.grade() >= 0.13 {
                    assert!(
                        !sampler.navigable(p, 0.5, 2.) && sampler.crossing(p).is_none(),
                        "unsafe {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn features_and_clearances() {
        let world = World::default();
        let s = world.sampler(Body::Planet);
        let map = s.channels.as_ref().unwrap().get().unwrap();
        let deltas = s.branches().iter().filter(|b| b.delta).count();
        let links = s.lakes().iter().filter(|l| l.downstream.is_some()).count();
        let falls = map.segments.iter().filter(|s| s.grade() > 2.).count();
        let rapids = map
            .segments
            .iter()
            .filter(|s| (0.13..2.).contains(&s.grade()))
            .count();
        eprintln!(
            "deltas {deltas} braids {} lake links {links} falls {falls} rapids {rapids}",
            s.branches().len() - deltas
        );
        assert!(deltas > 0 && deltas < s.branches().len() && links > 0 && falls > 0 && rapids > 0);
        for (i, lake) in s.lakes().iter().enumerate() {
            assert_eq!(s.water_at(lake.center).kind, WaterKind::Lake(i));
            if let Some(j) = lake.downstream {
                assert!(j < i && s.lakes()[j].level <= lake.level);
            }
        }
        for (i, b) in s.branches().iter().enumerate() {
            let path = s.branch_path(i).collect::<Vec<_>>();
            let main = s.river_path(b.reach).collect::<Vec<_>>();
            assert_eq!(path[0].direction, main[0].direction);
            if b.delta {
                assert_eq!(path[crate::branches::BRANCH_STEPS].level, 0.);
            } else {
                assert_eq!(
                    path[crate::branches::BRANCH_STEPS].direction,
                    main[STEPS].direction
                );
            }
            assert!(path.windows(2).all(|w| w[0].level >= w[1].level));
        }
        assert_eq!(s.branch_path(usize::MAX).count(), 0);
        let branches = s
            .branches()
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                let p = s
                    .branch_path(*i)
                    .nth(crate::branches::BRANCH_STEPS / 2)
                    .unwrap();
                s.water_at(p.direction).kind == WaterKind::Branch(*i)
            })
            .count();
        assert!(branches > s.branches().len() / 2);
        let (dir, c) = map
            .segments
            .iter()
            .find_map(|seg| {
                let p = Dir3::new(seg.a.point + seg.b.point).ok()?;
                Some((p, s.crossing(p)?))
            })
            .unwrap();
        assert!(c.bridge(c.span_m, c.deck_grade) && !c.bridge(c.span_m / 2., 1.));
        assert!(c.ford(c.depth_m, c.slope, c.speed_m_s) && !c.ford(0., 1., 5.));
        assert!(s.navigable(dir, 0., 0.) && !s.navigable(dir, 1., 5000.));
        assert_eq!(world.sampler(Body::Moon).water_at(dir).kind, WaterKind::Dry);
    }
}
