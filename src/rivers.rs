//! Drainage and storage on a separate, stable icosphere. Camera LOD cannot reroute a river.
use crate::{Body, WeatherFrame, World};
use bevy::{mesh::VertexAttributeValues, prelude::*};
use std::{cmp::Reverse, collections::BinaryHeap, f32::consts::TAU};

/// A linear reservoir with one downstream neighbor. Directions are planet-local.
#[derive(Debug)]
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
    /// Remaining channel path length to the outlet in meters.
    pub distance_to_sea_m: f32,
    /// Drainage level after filling local depressions.
    pub head: f32,
    cells: usize,
    length: f32,
    wet: f32,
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
pub struct RiverNetwork {
    reaches: Vec<Reach>,
    area_per_cell: f64,
    radius: f32,
    transfers: Vec<f64>,
}

impl RiverNetwork {
    /// Build a drainage graph. Cache it across simulation steps.
    pub fn new(world: World) -> Self {
        let mesh = world.mesh(Body::Planet, 95);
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
        let mut area = vec![1usize; pos.len()];
        for &i in order.iter().rev() {
            area[parent[i]] += area[i];
        }
        let mut local = area.clone();
        const MIN_AREA: usize = 10;
        for &i in &order {
            if area[i] >= MIN_AREA {
                local[parent[i]] -= area[i];
            }
        }
        let mut reaches = Vec::<Reach>::new();
        let mut id = vec![None; pos.len()];
        let dir = |i: usize| Vec3::from(pos[i]).normalize();
        let radius = world.profile.water.radius_m.clamp(20_000., 20_000_000.);
        for i in order {
            if area[i] < MIN_AREA {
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
                wet: uv[i][1],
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
        net
    }

    /// Channels ordered from outlets toward headwaters.
    pub fn reaches(&self) -> &[Reach] {
        &self.reaches
    }
    /// Sum of the volumes held by all reaches, in cubic meters.
    pub fn storage_m3(&self) -> f64 {
        self.reaches.iter().map(|r| r.storage_m3).sum()
    }

    fn rate(&self, i: usize, weather: &WeatherFrame, world: World) -> f64 {
        let r = &self.reaches[i];
        let rain = weather.sample(Dir3::new_unchecked(r.start)).precipitation;
        // Effective runoff in mm/h. Base flow retains a perennial component.
        let wet = (r.wet + world.profile.moisture).clamp(0., 1.);
        let input =
            (0.04 + 0.67 * wet * wet + 10. * rain) * world.profile.water.runoff.clamp(0., 3.);
        self.area_per_cell * (r.cells as f64) * (input as f64) / 3_600_000.
    }

    pub(crate) fn rescale(&mut self, world: World) {
        let radius = world.profile.water.radius_m.clamp(20_000., 20_000_000.);
        let factor = radius / self.radius;
        self.area_per_cell *= f64::from(factor).powi(2);
        self.radius = radius;
        for r in &mut self.reaches {
            r.distance_to_sea_m *= factor;
        }
        self.prime(world);
    }

    pub(crate) fn prime(&mut self, world: World) {
        // Steady inflow before the first frame, including upstream tributaries.
        self.transfers.fill(0.);
        for i in (0..self.reaches.len()).rev() {
            let q = self.rate(i, &WeatherFrame::default(), world) + self.transfers[i];
            let r = &mut self.reaches[i];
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
