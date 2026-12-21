//! Rendering bridge for catchment runoff. Spatial bins keep per-pixel queries local.
use crate::{RiverNetwork, World, material::Surface};
use bevy::{
    prelude::*,
    render::storage::ShaderBuffer,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

const SIDE: usize = 32;
const GRID: usize = SIDE * SIDE * SIDE;

struct Channels {
    network: RiverNetwork,
    data: Vec<Vec4>,
    // Each segment may overlap multiple bins. Cache its packet offsets.
    slots: Vec<(usize, usize)>,
    tick: Option<i64>,
    radius: f32,
    runoff: f32,
}
impl Channels {
    fn new(world: World) -> Self {
        let network = RiverNetwork::new(world);
        let mut bins = vec![Vec::new(); GRID];
        let cell = |p: Vec3| {
            ((p + 1.) * (SIDE as f32 / 2.))
                .as_uvec3()
                .min(UVec3::splat(SIDE as u32 - 1))
        };
        // Round bends through junctions. Tributaries meet at the
        // midpoint of the receiving reach even when their widths differ.
        let reaches = network.reaches();
        let mut source = vec![true; reaches.len()];
        for r in reaches {
            if let Some(k) = r.downstream {
                source[k] = false;
            }
        }
        let mut distance = vec![0.; reaches.len()];
        for (i, r) in reaches.iter().enumerate() {
            let a = if source[i] {
                r.start
            } else {
                r.start.lerp(r.end, 0.5)
            };
            let b = r.end;
            let c = r.downstream.map_or(b, |k| b.lerp(reaches[k].end, 0.5));
            let mut remaining = r.downstream.map_or(0., |k| distance[k]);
            let mut tail = c.normalize();
            for n in (0..5).rev() {
                let t = n as f32 / 5.;
                let head = a.lerp(b, t).lerp(b.lerp(c, t), t).normalize();
                let lo = cell(head.min(tail) - 0.005);
                let hi = cell(head.max(tail) + 0.005);
                remaining += head.distance(tail);
                for z in lo.z..=hi.z {
                    for y in lo.y..=hi.y {
                        for x in lo.x..=hi.x {
                            bins[x as usize + SIDE * (y as usize + SIDE * z as usize)]
                                .push((i, head, tail, remaining));
                        }
                    }
                }
                tail = head;
            }
            distance[i] = remaining;
        }
        let mut data = vec![Vec4::ZERO; 1 + GRID];
        data[0].x = SIDE as f32;
        let mut slots = Vec::new();
        for (i, bin) in bins.iter().enumerate() {
            let start = data.len();
            for &(j, a, b, distance) in bin {
                let r = &network.reaches()[j];
                slots.push((data.len(), j));
                data.push(a.extend(0.));
                data.push(b.extend(distance));
                data.push(Vec4::new(r.speed_m_s, 0., 0., 0.));
            }
            data[i + 1] = Vec4::new(start as f32, data.len() as f32, 0., 0.);
        }
        Self {
            network,
            data,
            slots,
            tick: None,
            runoff: world.profile.water.runoff,
            radius: world.profile.water.radius_m,
        }
    }

    fn advance(&mut self, world: World, seconds: f32) -> bool {
        let tick = (seconds * 4.).floor() as i64;
        if self.tick == Some(tick) {
            return false;
        }
        // The demo compresses catchment time by 300x. Bound replay after
        // large seeks and when a new planet enters a mature system.
        let last = self.tick.unwrap_or(0);
        let start = if tick < last || tick.saturating_sub(last) > 240 {
            self.network.prime(world);
            tick.saturating_sub(240).max(0)
        } else {
            last
        };
        for t in start..tick {
            self.network
                .step(world, &world.weather(t as f32 * 0.25), 75.);
        }
        self.tick = Some(tick);
        for &(offset, i) in &self.slots {
            let r = &self.network.reaches()[i];
            let q = r.discharge_m3_s as f32;
            self.data[offset].w = (5.5 * q.sqrt() / self.radius).min(0.0016);
            self.data[offset + 2].y = q;
        }
        true
    }
}

#[derive(Component)]
pub struct Rivers {
    task: Option<Task<Channels>>,
    current: Option<Channels>,
    buffer: Option<Handle<ShaderBuffer>>,
}
impl Rivers {
    pub fn new(world: World) -> Self {
        Self {
            task: Some(AsyncComputeTaskPool::get().spawn(async move { Channels::new(world) })),
            current: None,
            buffer: None,
        }
    }
    pub fn pending(&self) -> bool {
        self.task.is_some()
    }
    pub fn network(&self) -> Option<&RiverNetwork> {
        self.current.as_ref().map(|c| &c.network)
    }
}

pub struct RiverPlugin;
impl Plugin for RiverPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            route
                .after(crate::plugin::illuminate)
                .before(bevy::asset::AssetEventSystems),
        );
    }
}

fn route(
    mut rivers: Query<(&MeshMaterial3d<Surface>, &mut Rivers)>,
    mut surfaces: ResMut<Assets<Surface>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    for (handle, mut state) in &mut rivers {
        let Some(mut surface) = surfaces.get_mut(&handle.0) else {
            continue;
        };
        let Some(world) = surface.planet else {
            continue;
        };
        if let Some(task) = &mut state.task {
            let Some(channels) = check_ready(task) else {
                continue;
            };
            state.current = Some(channels);
            state.task = None;
        }
        let Rivers {
            current, buffer, ..
        } = &mut *state;
        let Some(channels) = current else {
            continue;
        };
        if channels.radius != world.profile.water.radius_m {
            channels.network.rescale(world);
            channels.radius = world.profile.water.radius_m;
            channels.tick = None;
        }
        if channels.runoff != world.profile.water.runoff {
            channels.network.prime(world);
            channels.runoff = world.profile.water.runoff;
            channels.tick = None;
        }
        if channels.advance(world, surface.weather.x) {
            let id = buffer
                .get_or_insert_with(|| buffers.add(ShaderBuffer::from(channels.data.clone())));
            if let Some(mut gpu) = buffers.get_mut(&*id) {
                gpu.clear();
                gpu.extend_from_slice(&channels.data);
            }
            surface.rivers = id.clone();
        }
    }
}
