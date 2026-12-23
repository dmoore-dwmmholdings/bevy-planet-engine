//! Rendering bridge for catchment runoff. Spatial bins keep per-pixel queries local.
use crate::{RiverNetwork, World, material::Surface};
use bevy::{
    prelude::*,
    render::storage::ShaderBuffer,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

const SIDE: usize = 32;
const GRID: usize = SIDE * SIDE * SIDE;
const STEPS: u8 = 5;

struct Slot {
    offset: usize,
    reach: usize,
    step: u8,
    source: bool,
}

struct Channels {
    network: RiverNetwork,
    data: Vec<Vec4>,
    // Each segment may overlap multiple bins. Cache its packet offsets.
    slots: Vec<Slot>,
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
        // The current's texture coordinate is travel time to the mouth.
        // Store it per unit radius so rescaling only changes the shader scale.
        let mut travel = vec![0.; reaches.len()];
        for (i, r) in reaches.iter().enumerate() {
            let a = if source[i] {
                r.start
            } else {
                r.start.lerp(r.end, 0.5)
            };
            let b = r.end;
            let c = r.downstream.map_or(b, |k| b.lerp(reaches[k].end, 0.5));
            let mut remaining = r.downstream.map_or(0., |k| travel[k]);
            let mut tail = c.normalize();
            for n in (0..STEPS).rev() {
                let t = n as f32 / STEPS as f32;
                let head = a.lerp(b, t).lerp(b.lerp(c, t), t).normalize();
                let lo = cell(head.min(tail) - 0.005);
                let hi = cell(head.max(tail) + 0.005);
                let time = head.distance(tail) / r.speed_m_s;
                let flow = Vec4::new(r.speed_m_s, remaining, 0., 0.);
                remaining += time;
                for z in lo.z..=hi.z {
                    for y in lo.y..=hi.y {
                        for x in lo.x..=hi.x {
                            bins[x as usize + SIDE * (y as usize + SIDE * z as usize)]
                                .push((i, head, tail, flow, n));
                        }
                    }
                }
                tail = head;
            }
            travel[i] = remaining;
        }
        let mut data = vec![Vec4::ZERO; 1 + GRID];
        data[0].x = SIDE as f32;
        let mut slots = Vec::new();
        for (i, bin) in bins.iter().enumerate() {
            let start = data.len();
            for &(j, a, b, flow, step) in bin {
                slots.push(Slot {
                    offset: data.len(),
                    reach: j,
                    step,
                    source: source[j],
                });
                data.push(a.extend(0.));
                data.push(b.extend(0.));
                data.push(flow);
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
        let reaches = self.network.reaches();
        let radius = self.radius.clamp(20_000., 20_000_000.);
        let width =
            |i: usize| (5.5 * (reaches[i].discharge_m3_s as f32).sqrt() / radius).min(0.0016);
        for slot in &self.slots {
            let i = slot.reach;
            let start = width(i);
            let end = reaches[i].downstream.map_or(start, width);
            let at = |step: u8| {
                let t = step as f32 / STEPS as f32;
                let taper = if slot.source { (t * 3.).min(1.) } else { 1. };
                taper * start.lerp(end, t * t * (3. - 2. * t))
            };
            self.data[slot.offset].w = at(slot.step);
            self.data[slot.offset + 1].w = at(slot.step + 1);
        }
        true
    }
}

/// Asynchronous river network state on the generated surface child.
#[derive(Component)]
pub struct Rivers {
    task: Option<Task<Channels>>,
    current: Option<Channels>,
    buffer: Option<Handle<ShaderBuffer>>,
}
impl Rivers {
    /// Schedule initial drainage generation on Bevy's compute pool.
    pub fn new(world: World) -> Self {
        Self {
            task: Some(AsyncComputeTaskPool::get().spawn(async move { Channels::new(world) })),
            current: None,
            buffer: None,
        }
    }
    /// Whether the initial network is still being built.
    pub fn pending(&self) -> bool {
        self.task.is_some()
    }
    /// Current channel states once generation completes.
    pub fn network(&self) -> Option<&RiverNetwork> {
        self.current.as_ref().map(|c| &c.network)
    }
}

/// Updates channel flow and GPU river buffers. Included in [`crate::PlanetPlugin`].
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn river_packets_share_width_and_travel_time_at_junctions() {
        let world = World::default();
        let mut channels = Channels::new(world);
        channels.advance(world, 1.);
        let reaches = channels.network.reaches();
        let mut heads = vec![None; reaches.len()];
        for slot in &channels.slots {
            if slot.step == 0 {
                let a = channels.data[slot.offset];
                let b = channels.data[slot.offset + 1];
                let flow = channels.data[slot.offset + 2];
                let time = flow.y + a.truncate().distance(b.truncate()) / flow.x;
                heads[slot.reach] = Some((a, time));
                if slot.source {
                    assert_eq!(a.w, 0.);
                }
            }
        }
        let mut joins = 0;
        for slot in &channels.slots {
            if slot.step == STEPS - 1
                && let Some(i) = reaches[slot.reach].downstream
            {
                let (head, time) = heads[i].unwrap();
                let tail = channels.data[slot.offset + 1];
                assert!(head.distance(tail) < 1e-6);
                assert_eq!(head.w, tail.w);
                assert_eq!(channels.data[slot.offset + 2].y, time);
                joins += 1;
            }
        }
        assert!(joins > 100);
    }
}
