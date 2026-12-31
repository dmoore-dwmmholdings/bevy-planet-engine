//! Secondary paths share the parent reach's discharge. They are never
//! additional catchments in the runoff integrator.
use crate::{
    Lake, SurfaceSampler,
    channels::{STEPS, Segment},
    rivers::Reach,
};
use bevy::prelude::*;

pub(crate) const BRANCH_STEPS: usize = 2 * STEPS;

/// A secondary channel around an island or a distributary reaching the sea.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Branch {
    /// Source reach in the drainage graph.
    pub reach: usize,
    /// True for a separate ocean outlet, false for a rejoining braid.
    pub delta: bool,
}

impl Segment {
    pub(crate) fn grade(&self) -> f32 {
        (self.a.level - self.b.level) / self.a.point.distance(self.b.point).max(1e-6)
    }
}

// Concentrate steep drops into a lip and a short face. Preserve every
// junction and keep both ends below the original ground. Recompute travel
// times once after moving the knots.
pub(crate) fn cascades(
    terrain: &SurfaceSampler,
    reaches: &[Reach],
    segments: &mut [Segment],
    lakes: &[Lake],
) {
    for (i, r) in reaches.iter().enumerate() {
        let offset = i * STEPS;
        let mut travel = r.downstream.map_or(0., |j| {
            let s = &segments[(j + 1) * STEPS - 1];
            s.travel + s.a.point.distance(s.b.point) / reaches[j].speed_m_s
        });
        let chain = &mut segments[offset..offset + STEPS];
        for k in 1..STEPS - 1 {
            let s = &chain[k];
            if s.grade() < 0.52
                || s.a.level - s.b.level < 0.0004
                || s.b.level < 0.0003
                || lakes
                    .iter()
                    .any(|l| l.center.distance(s.a.point) < l.extent + 0.006)
            {
                continue;
            }
            let p = s.a.point.lerp(s.b.point, 0.29).normalize();
            let cut = terrain.sample(p).x - s.b.level;
            if cut < 0. || p.distance(s.a.point) < 0.00012 {
                continue;
            }
            chain[k].b.point = p;
            chain[k].b.bank_span = (2.5 * chain[k].b.width + cut * 1.35).min(0.005);
            chain[k - 1].a = chain[k].b;
            break;
        }
        for s in chain {
            s.travel = travel;
            travel += s.a.point.distance(s.b.point) / r.speed_m_s;
        }
    }
}

pub(crate) fn generate(
    terrain: &SurfaceSampler,
    reaches: &[Reach],
    segments: &mut Vec<Segment>,
    lakes: &[Lake],
) -> Vec<Branch> {
    let mut branches = Vec::new();
    let mut split = vec![false; reaches.len()];
    for (i, r) in reaches.iter().enumerate() {
        // A coarse outlet may already be offshore. Allow the preceding
        // reach to split across the coastal plain instead.
        let outlet = r.downstream.filter(|&j| reaches[j].downstream.is_none());
        let delta = r.downstream.is_none() || outlet.is_some();
        let chain = &segments[i * STEPS..(i + 1) * STEPS];
        let head = chain[STEPS - 1].a;
        let tail = chain[0].b;
        if r.downstream.is_some_and(|j| split[j])
            || head.width < 0.00025
            || head.level - tail.level > 0.00075
            || head.point.distance(tail.point) < head.width * if delta { 2. } else { 5. }
            || lakes
                .iter()
                .any(|l| l.center.distance(head.point) < l.extent + 0.008)
        {
            continue;
        }
        let side = head.point.cross(tail.point).normalize_or_zero();
        // Probe opposing banks and pick the path requiring less excavation.
        let mut best = None;
        let mut cost = f32::INFINITY;
        'bank: for sign in [-1., 1.] {
            let mut path = [head; STEPS + 1];
            let mut score = 0.;
            let mut mouth = tail.point;
            if delta {
                let coast = outlet.map_or(tail.point, |j| reaches[j].end);
                mouth = (coast + side * (sign * 8. * head.width)).normalize();
                if terrain.sample(mouth).x > 0. || terrain.sample(head.point).x <= 0. {
                    continue;
                }
                let mut dry = head.point;
                for _ in 0..9 {
                    let mid = (dry + mouth).normalize();
                    if terrain.sample(mid).x <= 0. {
                        mouth = mid;
                    } else {
                        dry = mid;
                    }
                }
                if mouth.distance(head.point) < head.width * 4.
                    || mouth.distance(coast) < tail.width * 3.
                {
                    continue;
                }
            }
            for (k, p) in path.iter_mut().enumerate().skip(1) {
                let t = k as f32 / STEPS as f32;
                *p = chain[STEPS - k].b;
                if delta {
                    p.point = if k == STEPS {
                        mouth
                    } else {
                        // Follow the lower side of the route across the fan.
                        let direct = head.point.lerp(mouth, t);
                        let across = head.point.cross(mouth).normalize_or_zero();
                        let span = head.width * (std::f32::consts::PI * t).sin();
                        let low = terrain.sample((direct - across * span).normalize()).x;
                        let high = terrain.sample((direct + across * span).normalize()).x;
                        let bend = ((low - high) / (span * 0.5)).clamp(-1., 1.);
                        (direct + across * span * bend).normalize()
                    };
                    p.level = head.level * (1. - t);
                } else {
                    let spread = (3.2 + 0.8 * (sign * (t - 0.5) + 0.5))
                        * (std::f32::consts::PI * t).sin().max(0.);
                    p.point = (p.point + side * (sign * spread * head.width)).normalize();
                }
                p.width *= 0.53;
                let h = terrain.sample(p.point).x;
                let cut = h - p.level;
                if k == STEPS && delta {
                    if h > 0. {
                        continue 'bank;
                    }
                } else if k < STEPS {
                    if h <= 0. || !(0.0..0.00095).contains(&cut) {
                        continue 'bank;
                    }
                    score += cut;
                }
                p.bank_span = (p.width * 2.5 + cut.max(0.)).min(0.003);
            }
            if score < cost {
                cost = score;
                best = Some(path);
            }
        }
        if let Some(mut path) = best {
            path[0].width *= 0.42;
            path[0].bank_span = path[0].width * 2.5;
            if !delta {
                path[STEPS].point = tail.point;
                path[STEPS].width = tail.width * 0.42;
                path[STEPS].bank_span = path[STEPS].width * 2.5;
            }
            // Round bends with a quadratic subdivision. The original
            // split and rejoin stay fixed inside the parent channel.
            let smooth: [_; BRANCH_STEPS + 1] = std::array::from_fn(|k| {
                let j = k / 2;
                let mut p = path[j];
                if k % 2 == 1 {
                    let q = path[j + 1];
                    p.point = (p.point + q.point).normalize();
                    p.level = (p.level + q.level) * 0.5;
                    p.width = (p.width + q.width) * 0.5;
                    p.bank_span = (p.bank_span + q.bank_span) * 0.5;
                } else if j > 0 && j < STEPS {
                    p.point = (6. * p.point + path[j - 1].point + path[j + 1].point).normalize();
                }
                p
            });
            if smooth[1..BRANCH_STEPS]
                .iter()
                .any(|s| terrain.sample(s.point).x < s.level)
            {
                continue;
            }
            split[i] = true;
            let mut travel = if delta { 0. } else { chain[0].travel };
            for pair in smooth.windows(2).rev() {
                let (a, b) = (pair[0], pair[1]);
                segments.push(Segment { a, b, travel });
                travel += a.point.distance(b.point) / r.speed_m_s;
            }
            branches.push(Branch { reach: i, delta });
        }
    }
    branches
}
