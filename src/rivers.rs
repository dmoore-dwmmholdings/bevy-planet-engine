//! Drainage and storage on a separate, stable icosphere. Camera LOD cannot reroute a river.
use crate::{Body, WeatherFrame, World};
use bevy::{mesh::VertexAttributeValues, prelude::*};
use std::{cmp::Reverse, collections::BinaryHeap, f32::consts::TAU};

/// A point on the baked river centerline. Use [`crate::SurfaceSampler::river_path`]
/// to follow a reach from its head to the next junction or outlet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RiverSection {
    /// Body-local direction of this cross section.
    pub direction: Dir3,
    /// Water elevation above mean sea level in planet radii.
    pub level: f32,
    /// Full local width in meters, after valley confinement and taper.
    pub width_m: f32,
}

/// A linear reservoir with one downstream neighbor. Directions are planet-local.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Reach {
    /// Upstream direction on the unit sphere.
    pub start: Vec3,
    /// Downstream direction on the unit sphere.
    pub end: Vec3,
    /// Index of the receiving reach, or `None` at an outlet.
    pub downstream: Option<usize>,
    /// Volume held in this channel in cubic meters.
    pub storage_m3: f64,
    /// Current outflow in cubic meters per second.
    pub discharge_m3_s: f64,
    /// Mean channel flow speed in meters per second.
    pub speed_m_s: f32,
    /// Remaining path length to the sea or a closed basin, in meters.
    pub distance_to_sea_m: f32,
    /// Drainage level after filling local depressions.
    pub head: f32,
    cells: usize,
    length: f32,
    // Sum of effective base runoff over the local (non-tributary) cells.
    base_runoff: f64,
    /// Generated bank-to-bank width in meters, independent of weather playback.
    pub width_m: f32,
}

/// Water volumes entering and leaving the network during one integration step.
#[derive(Default, Debug)]
pub struct Balance {
    /// Total incoming volume in cubic meters.
    pub runoff_m3: f64,
    /// Total volume discharged at outlets in cubic meters.
    pub outlet_m3: f64,
}

/// Only channelized catchments are included. Flows are stored downstream first.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct RiverNetwork {
    reaches: Vec<Reach>,
    area_per_cell: f64,
    radius: f32,
    transfers: Vec<f64>,
}

impl RiverNetwork {
    pub(crate) fn empty() -> Self {
        Self {
            reaches: Vec::new(),
            area_per_cell: 0.,
            radius: 1.,
            transfers: Vec::new(),
        }
    }

    /// Build a drainage graph. Cache it across simulation steps.
    pub fn new(world: World) -> Self {
        Self::drain(world).0
    }
    pub(crate) fn drain(world: World) -> (Self, Vec<crate::Lake>) {
        let terrain = world.raw_sampler(Body::Planet);
        let mesh = terrain.mesh(191);
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            unreachable!()
        };
        let mut neighbors = vec![[u32::MAX; 6]; pos.len()];
        let indices = mesh.indices().unwrap().iter().collect::<Vec<_>>();
        for &[a, b, c] in indices.as_chunks::<3>().0 {
            for (i, j) in [(a, b), (b, c), (c, a)] {
                let row = &mut neighbors[i];
                let slot = row.iter_mut().find(|x| **x == u32::MAX).unwrap();
                *slot = j as u32;
            }
        }
        // Priority-Flood from every ocean outlet. A parent is finalized
        // before its child even on flats, so the receiver graph is acyclic.
        let mut parent = vec![usize::MAX; pos.len()];
        let mut queue = BinaryHeap::new();
        let mut level = vec![0.; pos.len()];
        for (i, s) in uv.iter().enumerate() {
            if s[0] <= 0. {
                parent[i] = i;
                queue.push(Reverse((0u32, i)));
            }
        }
        // On oceanless terrain, seed Priority-Flood from low, enclosed
        // depressions. Only one deep basin per geographic neighborhood
        // is eligible, so lesser pits still drain through a spillway.
        let mut closed = Vec::<crate::Lake>::new();
        if queue.is_empty() && world.profile.water.runoff > 0. {
            let mut pits = neighbors
                .iter()
                .enumerate()
                .filter_map(|(i, ns)| {
                    ns.iter()
                        .all(|&j| j == u32::MAX || uv[i][0] < uv[j as usize][0])
                        .then_some(i)
                })
                .collect::<Vec<_>>();
            pits.sort_unstable_by_key(|&i| (uv[i][0].to_bits(), i));
            for i in pits {
                let c = Vec3::from(pos[i]).normalize();
                if closed
                    .iter()
                    .any(|l| l.center.distance_squared(c) < 0.12 * 0.12)
                {
                    continue;
                }
                let floor = uv[i][0];
                if let Some(mut pool) = crate::lakes::basin(&terrain, c, floor, floor + 0.0012, 0.)
                {
                    pool.terminal = true;
                    parent[i] = i;
                    level[i] = pool.level;
                    queue.push(Reverse((pool.level.to_bits(), i)));
                    closed.push(pool);
                }
            }
        }
        let mut order = Vec::new();
        while let Some(Reverse((_, i))) = queue.pop() {
            if parent[i] != i {
                order.push(i);
            }
            for n in neighbors[i] {
                if n == u32::MAX {
                    continue;
                }
                let j = n as usize;
                if parent[j] != usize::MAX {
                    continue;
                }
                parent[j] = i;
                level[j] = uv[j][0].max(level[i]);
                queue.push(Reverse((level[j].to_bits(), j)));
            }
        }
        // Prefer the steepest descent per unit distance. A strict drop always
        // precedes us in flood order. Keep the flood tree to escape level basins.
        let dir = |i: usize| Vec3::from(pos[i]).normalize();
        for &i in &order {
            let mut best = 0.;
            let p = dir(i);
            for &n in &neighbors[i] {
                let j = n as usize;
                if n != u32::MAX && level[j] < level[i] {
                    let grade = (level[i] - level[j]) / p.distance(dir(j));
                    if grade > best {
                        best = grade;
                        parent[i] = j;
                    }
                }
            }
        }
        // Integrate runoff before selecting channels. At four times the old
        // sample density, 40 moderately wet cells cover the old ten-cell area.
        let mut area = vec![1usize; pos.len()];
        let mut runoff: Vec<f64> = uv
            .iter()
            .map(|v| {
                let wet = (v[1] + world.profile.moisture).clamp(0., 1.) as f64;
                0.04 + 0.67 * wet * wet
            })
            .collect();
        for &i in order.iter().rev() {
            area[parent[i]] += area[i];
            runoff[parent[i]] += runoff[i];
        }
        const CHANNEL_THRESHOLD: f64 = 40. * 0.4;
        let mut local = area;
        let mut base = runoff.clone();
        // Subtract whole upstream basins in downstream-first order.
        for &i in &order {
            if runoff[i] >= CHANNEL_THRESHOLD {
                base[parent[i]] -= runoff[i];
                local[parent[i]] -= local[i];
            }
        }
        let mut reaches = Vec::<Reach>::new();
        let mut id = vec![None; pos.len()];
        let radius = world.profile.physics.radius();
        for i in order {
            if runoff[i] < CHANNEL_THRESHOLD {
                continue;
            }
            let j = parent[i];
            let start = dir(i);
            let end = dir(j);
            let length = start.distance(end);
            let grade = (level[i] - level[j]) / length;
            let speed = (0.55 + 4.2 * grade.sqrt()).min(4.);
            let downstream: Option<usize> = id[j];
            let distance = downstream.map_or(0., |index| reaches[index].distance_to_sea_m);
            id[i] = Some(reaches.len());
            reaches.push(Reach {
                start,
                end,
                downstream,
                speed_m_s: speed,
                storage_m3: 0.,
                discharge_m3_s: 0.,
                cells: local[i],
                length,
                base_runoff: base[i],
                width_m: 0.,
                distance_to_sea_m: length * radius + distance,
                head: level[i],
            });
        }
        let mut net = Self {
            transfers: vec![0.; reaches.len()],
            reaches,
            radius,
            area_per_cell: 2. * TAU as f64 * (radius as f64).powi(2) / pos.len() as f64,
        };
        net.prime(world);
        closed.retain_mut(|pool| {
            let Some(i) = net.reaches.iter().position(|r| {
                r.downstream.is_none() && r.end.distance_squared(*pool.center) < 1e-10
            }) else {
                return false;
            };
            pool.spillway = i;
            true
        });
        (net, closed)
    }

    /// Channels ordered from outlets toward headwaters.
    pub fn reaches(&self) -> &[Reach] {
        &self.reaches
    }
    pub(crate) fn buffer_bytes(&self) -> usize {
        self.reaches.capacity() * size_of::<Reach>() + self.transfers.capacity() * size_of::<f64>()
    }

    /// Sum of the volumes held by all reaches, in cubic meters.
    pub fn storage_m3(&self) -> f64 {
        self.reaches.iter().map(|r| r.storage_m3).sum()
    }

    fn rate(&self, i: usize, weather: &WeatherFrame, world: World) -> f64 {
        let r = &self.reaches[i];
        let rain = weather.sample(Dir3::new_unchecked(r.start)).precipitation;
        // Effective runoff in mm/h. Base flow retains a perennial component.
        let input = r.base_runoff + 10. * rain as f64 * r.cells as f64;
        self.area_per_cell * input * world.profile.water.runoff.clamp(0., 3.) as f64 / 3_600_000.
    }

    fn prime(&mut self, world: World) {
        // Steady inflow before the first frame, including upstream tributaries.
        self.transfers.fill(0.);
        for i in (0..self.reaches.len()).rev() {
            let q = self.rate(i, &WeatherFrame::default(), world) + self.transfers[i];
            let r = &mut self.reaches[i];
            // A broad lowland channel narrows in steep, confined reaches.
            // Scale discharge to the default 100 km world before shaping it.
            let scale = self.radius / 100_000.;
            let flow = q as f32 / (scale * scale);
            let confinement = (r.speed_m_s - 0.55) / 3.45;
            r.width_m = scale * (12. * flow.powf(0.58) * (1.4 - 0.85 * confinement)).min(320.);
            // Keep positive flows resolvable in unit-sphere f32 coordinates,
            // including tapered source sections. Zero runoff stays dry.
            if q > 0. {
                r.width_m = r.width_m.max(self.radius * 0.000004);
            }
            r.storage_m3 = q * (r.length * self.radius / r.speed_m_s) as f64;
            r.discharge_m3_s = q;
            if let Some(j) = r.downstream {
                self.transfers[j] += q;
            }
        }
    }

    /// Advance by physical seconds. Exact linear-reservoir decay with
    /// constant mean inflow over this interval. No flow leaves a reach twice.
    pub fn step(&mut self, world: World, weather: &WeatherFrame, dt: f64) -> Balance {
        let mut balance = Balance::default();
        if dt <= 0. || !dt.is_finite() {
            return balance;
        }
        self.transfers.fill(0.);
        for i in (0..self.reaches.len()).rev() {
            let runoff = self.rate(i, weather, world) * dt;
            balance.runoff_m3 += runoff;
            let input = runoff + self.transfers[i];
            let r = &mut self.reaches[i];
            let tau = (r.length * self.radius / r.speed_m_s) as f64;
            let release = -(-dt / tau).exp_m1();
            let out = r.storage_m3 * release + input * (1. - tau * release / dt).max(0.);
            r.storage_m3 = (r.storage_m3 + input - out).max(0.);
            r.discharge_m3_s = out / dt;
            if let Some(j) = r.downstream {
                self.transfers[j] += out;
            } else {
                balance.outlet_m3 += out;
            }
        }
        balance
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_geometry_is_deterministic_and_varies_with_runoff() {
        let world = World::default();
        let mut net = RiverNetwork::new(world);
        let widths =
            |net: &RiverNetwork| net.reaches().iter().map(|r| r.width_m).collect::<Vec<_>>();
        let baked = widths(&net);
        assert_eq!(baked, widths(&RiverNetwork::new(world)));
        let mut sorted = baked.clone();
        sorted.sort_by(f32::total_cmp);
        let n = sorted.len();
        eprintln!(
            "{n} reaches, widths p10/p50/p90/max = {:?} m",
            [
                sorted[n / 10],
                sorted[n / 2],
                sorted[n * 9 / 10],
                sorted[n - 1]
            ]
        );
        assert!(sorted[0] > 0. && sorted[n - 1].is_finite());
        assert!(sorted[n * 9 / 10] > sorted[n / 10] * 2.);
        for r in net.reaches() {
            if let Some(j) = r.downstream {
                assert!(net.reaches()[j].discharge_m3_s >= r.discharge_m3_s);
            }
        }
        net.step(world, &world.weather(33.), 600.);
        assert_eq!(baked, widths(&net));
        let mut dry = world;
        dry.profile.water.runoff = 0.;
        assert!(
            RiverNetwork::new(dry)
                .reaches()
                .iter()
                .all(|r| r.width_m == 0.)
        );
    }

    #[test]
    fn drainage_reaches_sea_and_preserves_volume() {
        let mut world = World::default();
        let mut net = RiverNetwork::new(world);
        assert!(net.reaches.len() > 100);
        for (i, r) in net.reaches().iter().enumerate() {
            if let Some(j) = r.downstream {
                assert!(j < i);
                assert!(net.reaches[j].head <= r.head);
                assert_eq!(net.reaches[j].start, r.end);
            }
        }
        let start = net.storage_m3();
        let mut total = 0.;
        for t in 0..128 {
            let weather = world.weather(t as f32);
            let change = net.step(world, &weather, 75.);
            total += change.runoff_m3 - change.outlet_m3;
        }
        assert!((net.storage_m3() - start - total).abs() < 1e-6 * start);
        assert!(net.storage_m3() > start);
        let wet = net.storage_m3();
        world.profile.water.runoff = 0.;
        for _ in 0..64 {
            let change = net.step(world, &world.weather(0.), 200.);
            assert_eq!(change.runoff_m3, 0.);
        }
        assert!(net.storage_m3() < wet);
        assert!(
            net.reaches
                .iter()
                .all(|r| r.storage_m3 >= 0. && r.discharge_m3_s >= 0.)
        );
    }
}
