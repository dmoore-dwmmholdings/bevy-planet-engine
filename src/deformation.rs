//! Runtime battle damage in body-local coordinates. All lengths are fractions
//! of the body's nominal radius. Keep a separate component for each body.
use crate::{SurfaceProbe, SurfaceSampler, SurfaceSite};
use bevy::{prelude::*, render::storage::ShaderBuffer};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// Hard limit on physical craters. Reject further excavations when full.
pub const MAX_IMPACTS: usize = 32_768;
/// Cosmetic strikes share no budget with physics. Oldest scars expire first.
pub const MAX_SCARS: usize = 512;
/// Maximum live tread segments per body. Oldest segments expire first.
pub const MAX_TRACKS: usize = 32_768;
const SCALE: f32 = 128.;
const LIMIT: f32 = 0.008;

/// A strike at a body-local ground hit. Zero depth makes a cosmetic dent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Impact {
    /// Direction from the body center to the contact.
    pub center: Dir3,
    /// Distance to the raised lip (chord on the unit sphere).
    pub radius: f32,
    /// Positive excavation below the original bed, or zero for shading only.
    pub depth: f32,
}

impl Impact {
    /// Conservative reach including displaced soil, for invalidating local routes or colliders.
    pub fn reach(self) -> f32 {
        1.6 * self.radius
    }

    // Keep in sync with the shader. Smooth joins at the lip and undisturbed ground.
    fn offset(self, p: Vec3) -> f32 {
        let r = self.center.distance(p) / self.radius;
        let t = ((r - 1.) / 0.6).clamp(0., 1.);
        let rim = 0.19 * (1. - t * t * (3. - 2. * t));
        self.depth * (rim - 1.19 * (1. - r * r).max(0.).powi(2))
    }
}

/// Cursor into one body's ordered, append-only physical changes.
/// Keep one cursor per consumer. Cosmetic marks and weather never advance it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainRevision(u64, usize);

#[derive(Debug)]
struct History(u64);
impl Default for History {
    fn default() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Craters {
    hits: Vec<Impact>,
    cells: HashMap<IVec3, Vec<usize>>,
    pub(crate) bound: f32,
}

impl Craters {
    pub(crate) fn offset(&self, p: Vec3) -> f32 {
        if self.bound == 0. {
            return 0.;
        }
        let Some(indices) = self.cells.get(&(p * SCALE).floor().as_ivec3()) else {
            return 0.;
        };
        indices
            .iter()
            .map(|&i| self.hits[i].offset(p))
            .sum::<f32>()
            .clamp(-LIMIT, LIMIT)
    }
}

#[derive(Clone, Copy)]
struct Track {
    from: Dir3,
    to: Dir3,
    width: f32,
    distance: f32,
    strength: f32,
}

/// A distance-based stroke emitter for one belt or wheel. Keep it across
/// ticks. Use [Self::lift] on loss of contact or teleport. This limits the
/// number of stored strokes independently of the display and tick rates.
#[derive(Default, Clone, Copy, Debug)]
pub struct Tread {
    anchor: Option<Dir3>,
    phase: f32,
}

impl Tread {
    /// Start a fresh tread at the next contact.
    pub fn lift(&mut self) {
        *self = Self::default();
    }

    /// Sample contact each simulation step. Returns true when a segment is
    /// written. Accumulate short steps until one tread width has been swept.
    /// The last partial width is hidden under the vehicle. Gaps beyond
    /// 0.002 body radii start a new trail instead of drawing across a jump.
    pub fn touch(&mut self, layer: &mut Deformation, point: Dir3, width: f32) -> bool {
        if !(2e-6..=0.001).contains(&width) {
            self.lift();
            return false;
        }
        let Some(prev) = self.anchor else {
            self.anchor = Some(point);
            return false;
        };
        let len = prev.distance(*point);
        if len < width {
            return false;
        }
        self.anchor = Some(point);
        if !layer.track(prev, point, width, self.phase) {
            self.phase = 0.;
            return false;
        }
        self.phase = (self.phase + len).rem_euclid(0.55 * width);
        true
    }
}

/// Optional runtime layer on a [celestial body](crate::CelestialBody).
/// Apply impacts on the simulation tick, then use [site](Self::site) and
/// [probe](Self::probe) with the original cached sampler for gameplay.
/// The renderer picks up the same layer in PostUpdate.
#[derive(Component, Default)]
pub struct Deformation {
    history: History,
    pub(crate) craters: Arc<Craters>,
    scars: VecDeque<Impact>,
    tracks: VecDeque<Track>,
    dirty: bool,
    moving_dirty: bool,
    moving: Option<Handle<ShaderBuffer>>,
    buffer: Option<Handle<ShaderBuffer>>,
    canopy_len: usize,
}

impl Deformation {
    /// Snapshot the current cursor, including the identity of this layer.
    pub fn revision(&self) -> TerrainRevision {
        TerrainRevision(self.history.0, self.impacts().len())
    }

    /// All accepted physical impacts since the last read, in simulation order.
    /// A different or replaced layer returns None. Rebuild dependent data in that case.
    pub fn changes_since(&self, cursor: TerrainRevision) -> Option<&[Impact]> {
        if cursor.0 != self.history.0 {
            return None;
        }
        self.impacts().get(cursor.1..)
    }

    /// Borrow a single view of the bed, water, contacts and crossings for this tick.
    pub fn surface<'a>(&'a self, base: &'a SurfaceSampler) -> crate::SurfaceQuery<'a> {
        crate::SurfaceQuery {
            base,
            layer: Some(self),
        }
    }

    /// Record an impact. Returns false without modifying state for invalid sizes
    /// or an excavation with a full physical log. Radius must be in `[0.000001, 0.012]`, depth in `[0, radius/2]`.
    pub fn impact(&mut self, hit: Impact) -> bool {
        if !(1e-6..=0.012).contains(&hit.radius)
            || !(0. ..=0.5 * hit.radius).contains(&hit.depth)
            || (hit.depth > 0. && self.craters.hits.len() >= MAX_IMPACTS)
        {
            return false;
        }
        if hit.depth > 0. {
            let field = Arc::make_mut(&mut self.craters);
            field.bound = (field.bound + hit.depth).min(LIMIT);
            let extent = Vec3::splat(hit.reach());
            cells(*hit.center - extent, *hit.center + extent, SCALE, |key| {
                field.cells.entry(key).or_default().push(field.hits.len());
            });
            field.hits.push(hit);
        } else {
            if self.scars.len() == MAX_SCARS {
                self.scars.pop_front();
            }
            self.scars.push_back(hit);
        }
        self.dirty = true;
        true
    }

    /// Physical impacts in application order. Replay into an empty layer on restore.
    pub fn impacts(&self) -> &[Impact] {
        &self.craters.hits
    }

    /// Retained zero-depth strikes, oldest first.
    pub fn scars(&self) -> impl ExactSizeIterator<Item = &Impact> {
        self.scars.iter()
    }

    /// Sweep a single tire or belt between contact points. Supply cumulative travel
    /// at the start for continuous tread spacing. Reject teleports over 0.002 radii.
    /// Width is the full tread width, in `[0.000002, 0.001]`.
    pub fn track(&mut self, from: Dir3, to: Dir3, width: f32, distance: f32) -> bool {
        if !(2e-6..=0.001).contains(&width)
            || !distance.is_finite()
            || !(1e-7..=0.002).contains(&from.distance(*to))
        {
            return false;
        }
        if self.tracks.len() == MAX_TRACKS {
            self.tracks.pop_front();
        }
        self.tracks.push_back(Track {
            from,
            to,
            width,
            distance: distance.rem_euclid(0.55 * width),
            strength: 1.,
        });
        self.moving_dirty = true;
        true
    }

    /// Number of live tire or belt strokes.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Advance wear by simulation seconds. Return local exposure in `[0, 1]` from
    /// rain, blown dust or another effect. Dry prints last 120 s, saturated ones 8 s.
    /// Run at a coarse fixed cadence. Persistent impacts are unaffected.
    pub fn weather(&mut self, seconds: f32, exposure: impl Fn(Dir3) -> f32) {
        if seconds <= 0. || !seconds.is_finite() || self.tracks.is_empty() {
            return;
        }
        self.tracks.retain_mut(|track| {
            // Normalizing the chord midpoint is stable even when the two
            // directions are close enough for their dot product to round to 1.
            let wet = exposure(Dir3::new(*track.from + *track.to).unwrap());
            let wet = if wet.is_finite() {
                wet.clamp(0., 1.)
            } else {
                0.
            };
            track.strength -= seconds * ((1. + 14. * wet) / 120.);
            track.strength > 0.
        });
        self.moving_dirty = true;
    }

    /// Authoritative bed. Existing water surfaces keep their level. New cuts
    /// below mean sea level on planets fill to zero. Moons remain dry.
    pub fn site(&self, base: &SurfaceSampler, direction: Dir3) -> SurfaceSite {
        self.adjust(base.site(direction), base.has_sea_level())
    }

    pub(crate) fn adjust(&self, mut site: SurfaceSite, sea: bool) -> SurfaceSite {
        let offset = self.craters.offset(*site.direction);
        if offset != 0. {
            site.elevation += offset;
            site.depth = if site.depth > 0. {
                (site.depth - offset).max(0.)
            } else if sea {
                (-site.elevation).max(0.)
            } else {
                0.
            };
        }
        site
    }

    /// Fit the same support plane as [SurfaceSampler::probe] on the changed bed.
    pub fn probe(
        &self,
        base: &SurfaceSampler,
        direction: Dir3,
        radius: f32,
    ) -> Option<SurfaceProbe> {
        base.probe_with(direction, radius, |d| self.site(base, d))
    }

    /// Build a fixed-resolution collision snapshot including the displaced bed.
    /// Prefer direct samples for live movement and sub-triangle details.
    pub fn bed_mesh(&self, base: &SurfaceSampler, subdivisions: u16) -> Mesh {
        base.build_mesh(subdivisions, true, Some(&self.craters))
    }

    /// Local collision grid in unit body space. Supply a stable tangent frame
    /// (+Z outward), half-width in radii and the number of cells along one edge.
    /// Rebuild only overlapping tiles on a hit. Vertices sample the bed, including
    /// underwater ground. Even resolutions include the exact center.
    /// Returns `None` for invalid inputs or if single-precision positions
    /// collapse or invert a triangle. Widen the patch or reduce the cell count.
    pub fn collision_patch(
        &self,
        base: &SurfaceSampler,
        frame: Quat,
        half_width: f32,
        cells: u16,
    ) -> Option<Mesh> {
        crate::CollisionTile::new(self.surface(base), frame, half_width, cells).map(|t| t.mesh())
    }

    // Binding 11 is shared with canopy coverage. Its optional prefix remains
    // addressable by the original canopy shader. Skip idle uploads.
    pub(crate) fn upload(
        &mut self,
        buffers: &mut Assets<ShaderBuffer>,
        canopy: &[f32],
        changed: bool,
    ) -> Option<(Handle<ShaderBuffer>, Handle<ShaderBuffer>, f32)> {
        if self.tracks.is_empty() && self.impacts().is_empty() && self.scars.is_empty() {
            return None;
        }
        if self.buffer.is_none() || self.dirty || changed || self.canopy_len != canopy.len() {
            let mut data = canopy.to_vec();
            self.pack(&mut data);
            let buffer = ShaderBuffer::from(data);
            if let Some(h) = &self.buffer {
                buffers.insert(h.id(), buffer).unwrap();
            } else {
                self.buffer = Some(buffers.add(buffer));
            }
            self.canopy_len = canopy.len();
            self.dirty = false;
        }
        if self.moving_dirty || self.moving.is_none() {
            let mut data = Vec::new();
            self.pack_tracks(&mut data);
            let buffer = ShaderBuffer::from(data);
            if let Some(h) = &self.moving {
                buffers.insert(h.id(), buffer).unwrap();
            } else {
                self.moving = Some(buffers.add(buffer));
            }
            self.moving_dirty = false;
        }
        Some((
            self.buffer.clone()?,
            self.moving.clone()?,
            (canopy.len() + 1) as f32,
        ))
    }

    // Two spatial hash tables. A vertex visits only the impact table. Each
    // bucket references records once even if several covered cells hash alike.
    fn pack(&self, out: &mut Vec<f32>) {
        let header = out.len();
        let hits = self.impacts().iter().chain(self.scars.iter());
        let reach = hits.clone().map(|h| h.reach()).fold(0., f32::max);
        let impact_scale = (0.5 / reach).clamp(64., 16384.);
        out.extend([0., impact_scale]);
        out[header] = table(
            out,
            hits.map(|h| {
                let c = *h.center;
                let e = Vec3::splat(h.reach());
                (
                    c - e,
                    c + e,
                    [c.x, c.y, c.z, h.radius, h.depth, 0., 0., 0., 0.],
                )
            }),
            impact_scale,
        );
    }

    // Independent buffer, so driving and weather never repack a planet's
    // entire crater history. Empty tables have a valid two-word header.
    fn pack_tracks(&self, out: &mut Vec<f32>) {
        let header = out.len();
        let extent = self
            .tracks
            .iter()
            .map(|t| t.from.distance(*t.to) + 1.6 * t.width)
            .fold(0., f32::max);
        let track_scale = (1. / extent).clamp(512., 16384.);
        out.extend([0., track_scale]);
        out[header] = table(
            out,
            self.tracks.iter().map(|t| {
                let a = *t.from;
                let b = *t.to;
                let e = Vec3::splat(t.width * 0.8);
                (
                    a.min(b) - e,
                    a.max(b) + e,
                    [
                        a.x, a.y, a.z, t.width, b.x, b.y, b.z, t.distance, t.strength,
                    ],
                )
            }),
            track_scale,
        );
    }
}

fn cells(lo: Vec3, hi: Vec3, scale: f32, mut visit: impl FnMut(IVec3)) {
    let a = (lo * scale).floor().as_ivec3();
    let b = (hi * scale).floor().as_ivec3();
    for x in a.x..=b.x {
        for y in a.y..=b.y {
            for z in a.z..=b.z {
                visit(IVec3::new(x, y, z));
            }
        }
    }
}

fn table(
    out: &mut Vec<f32>,
    records: impl Iterator<Item = (Vec3, Vec3, [f32; 9])>,
    scale: f32,
) -> f32 {
    let mut records = records.peekable();
    if records.peek().is_none() {
        return 0.;
    }
    let start = out.len();
    let size = (records.size_hint().0 * 4).next_power_of_two().max(16);
    out.push((size - 1) as f32);
    out.resize(start + 8 + size, 0.);
    let mut min = Vec3::splat(2.);
    let mut max = -min;
    let mut refs = Vec::with_capacity(records.size_hint().0 * 4);
    let mut counts = vec![0usize; size];
    for (lo, hi, record) in records {
        min = min.min(lo);
        max = max.max(hi);
        let id = out.len();
        out.extend(record);
        cells(lo, hi, scale, |key| {
            let p = (key + IVec3::splat(32768)).as_uvec3();
            let hash = p.x.wrapping_mul(73856093)
                ^ p.y.wrapping_mul(19349663)
                ^ p.z.wrapping_mul(83492791);
            let bucket = hash as usize & (size - 1);
            // Scratch the last record ID into the unused offset slot so a
            // hash collision cannot double-apply the same displacement.
            let last = &mut out[start + 7 + bucket];
            if *last != id as f32 {
                *last = id as f32;
                refs.push((bucket as u32, id as u32));
                counts[bucket] += 1;
            }
        });
    }
    out[start + 1..start + 4].copy_from_slice(&min.to_array());
    out[start + 4..start + 7].copy_from_slice(&max.to_array());
    // Stable counting sort keeps each bucket in event order, in linear time.
    let mut index = out.len();
    for (i, count) in counts.iter_mut().enumerate() {
        out[start + 7 + i] = index as f32;
        let len = *count;
        *count = index;
        index += len;
    }
    out[start + 7 + size] = index as f32;
    out.resize(index, 0.);
    for (bucket, id) in refs {
        let dst = &mut counts[bucket as usize];
        out[*dst] = id as f32;
        *dst += 1;
    }
    start as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, GroundIndex, World};

    const HIT: Impact = Impact {
        center: Dir3::Z,
        radius: 0.002,
        depth: 0.00055,
    };

    fn at(x: f32) -> Dir3 {
        Dir3::new(Vec3::new(x, 0., 1.)).unwrap()
    }

    #[test]
    fn distance_based_strokes_do_not_bridge_jumps_or_repack_impacts() {
        let mut field = Deformation::default();
        let mut belt = Tread::default();
        assert!(field.impact(HIT));
        let mut buffers = Assets::default();
        let (static_handle, _, _) = field.upload(&mut buffers, &[], false).unwrap();
        // Unmodified impact buffers are not rewritten by subsequent motion.

        for i in 0..=1000 {
            belt.touch(&mut field, at(i as f32 * 0.000001), 0.0001);
        }
        assert!((9..=10).contains(&field.track_count()));
        assert!(!belt.touch(&mut field, Dir3::X, 0.0001));
        belt.lift();
        assert!(!belt.touch(&mut field, Dir3::Z, 0.0001));
        assert!(!field.dirty && field.moving_dirty);
        let (h, _, _) = field.upload(&mut buffers, &[], false).unwrap();
        assert_eq!(h, static_handle);

        assert!(!field.dirty && !field.moving_dirty);
    }

    #[test]
    fn rim_floor_and_overlap_are_local_and_bounded() {
        let mut layer = Deformation::default();
        assert!(layer.impact(HIT));
        let field = &layer.craters;
        assert!((field.offset(Vec3::Z) + HIT.depth).abs() < 1e-8);
        assert!((field.offset(*at(HIT.radius)) - 0.19 * HIT.depth).abs() < 1e-8);
        assert_eq!(field.offset(*at(HIT.reach() + 1e-6)), 0.);
        for i in -100..=100 {
            let p = *at(i as f32 * 0.00005);
            assert_eq!(field.offset(p), HIT.offset(p));
        }
        for _ in 0..20 {
            assert!(layer.impact(HIT));
        }
        assert_eq!(layer.craters.offset(Vec3::Z), -LIMIT);
        let mut replay = Deformation::default();
        for &h in layer.impacts() {
            assert!(replay.impact(h));
        }
        assert_eq!(
            layer.craters.offset(*at(0.0019)),
            replay.craters.offset(*at(0.0019))
        );
        for x in [-1., f32::NAN, f32::INFINITY, 1.] {
            assert!(!layer.impact(Impact { depth: x, ..HIT }));
            assert!(!layer.impact(Impact { radius: x, ..HIT }));
        }
        assert_eq!(layer.impacts().len(), 21);
    }

    #[test]
    fn physical_bed_probe_mesh_and_visible_vertex_agree() {
        let base = World::default().sampler(Body::Moon);
        let mesh = base.bed_mesh(12);
        let positions = |m: &Mesh| {
            m.attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()[0]
        };
        let d = Dir3::new(positions(&mesh).into()).unwrap();
        let original = base.site(d);
        let mut layer = Deformation::default();
        let mut ground = GroundIndex::build(&mesh, Body::Moon);
        assert!(layer.impact(Impact { center: d, ..HIT }));
        ground.craters = Some(layer.craters.clone());
        let site = layer.site(&base, d);
        let changed = layer.bed_mesh(&base, 12);
        assert!((original.elevation - HIT.depth - site.elevation).abs() < 1e-7);
        assert_eq!(site.depth, 0.);
        assert_eq!(layer.probe(&base, d, 0.0002).unwrap().site, site);
        assert!((Vec3::from(positions(&changed)).length() - site.radius()).abs() < 1e-6);
        let vertex = ground.terrain_point(d, *d * 1.05).unwrap();
        assert!((vertex.length() - site.radius()).abs() < 1e-6);
        assert_eq!(base.site(d), original);
        let mut world = World::default();
        world.profile.water.runoff = 0.;
        world.sea_level = 0.05;
        let wet = world.sampler(Body::Planet);
        let flooded = layer.site(&wet, d);
        assert!(flooded.depth > 0.);
        assert!((flooded.radius() - 1.).abs() < 1e-7);
    }

    #[test]
    fn tread_and_small_strike_never_move_the_bed() {
        let base = World::default().sampler(Body::Moon);
        let mut layer = Deformation::default();
        assert!(layer.impact(Impact { depth: 0., ..HIT }));
        assert!(!layer.track(Dir3::Z, Dir3::X, 0.0001, 0.));
        assert!(!layer.track(Dir3::Z, Dir3::Z, 0.0001, 0.));
        for i in 0..MAX_TRACKS + 1 {
            assert!(layer.track(
                at(0.),
                at(if i % 2 == 0 { 0.0004 } else { -0.0004 }),
                0.0001,
                0.
            ));
        }
        assert_eq!(layer.track_count(), MAX_TRACKS);
        assert_eq!(layer.site(&base, Dir3::Z), base.site(Dir3::Z));
        layer.weather(9., |d| if d.x > 0. { 1. } else { 0. });
        assert_eq!(layer.track_count(), MAX_TRACKS / 2);
        layer.weather(120., |_| 0.);
        assert_eq!(layer.track_count(), 0);
        assert_eq!(layer.scars().len(), 1);
        assert!(layer.impacts().is_empty());
    }

    #[test]
    fn cosmetic_fire_cannot_exhaust_or_evict_the_physical_log() {
        let mut layer = Deformation::default();
        let scar = Impact { depth: 0., ..HIT };
        for _ in 0..MAX_SCARS + 1 {
            assert!(layer.impact(scar));
        }
        assert_eq!(layer.scars().len(), MAX_SCARS);
        for _ in 0..MAX_IMPACTS {
            assert!(layer.impact(HIT));
        }
        assert!(!layer.impact(HIT));
        let snapshot = layer.craters.clone();
        assert!(layer.impact(scar));
        assert!(Arc::ptr_eq(&snapshot, &layer.craters));
        assert_eq!(layer.impacts().len(), MAX_IMPACTS);
    }

    #[test]
    fn hit_during_refinement_survives_publication_and_layer_removal() {
        use crate::{TerrainLod, TerrainLodPlugin, material::Surface};
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TerrainLodPlugin))
            .init_resource::<Assets<Mesh>>();
        let world = World::default();
        let mesh = world.mesh(Body::Moon, 16);
        let d = Dir3::new(
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                .unwrap()
                .as_float3()
                .unwrap()[0]
                .into(),
        )
        .unwrap();
        let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let root = app.world_mut().spawn(Deformation::default()).id();
        let mut lod = TerrainLod::new(handle.clone(), world, Body::Moon);
        lod.enable_ground_contacts();
        let terrain = app
            .world_mut()
            .spawn((
                ChildOf(root),
                lod,
                Mesh3d(handle),
                MeshMaterial3d::<Surface>::default(),
                InheritedVisibility::VISIBLE,
                GlobalTransform::IDENTITY,
            ))
            .id();
        let eye = *d * 1.035;
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(eye)));
        app.update();
        let sample = |app: &App| {
            app.world()
                .get::<TerrainLod>(terrain)
                .unwrap()
                .ground()
                .unwrap()
                .terrain_point(d, eye)
                .unwrap()
                .length()
        };
        let original = sample(&app);
        assert!(app.world().get::<TerrainLod>(terrain).unwrap().pending());
        assert!(
            app.world_mut()
                .get_mut::<Deformation>(root)
                .unwrap()
                .impact(Impact { center: d, ..HIT })
        );
        let start = std::time::Instant::now();
        loop {
            app.update();
            assert!((original - HIT.depth - sample(&app)).abs() < 2e-6);
            if !app.world().get::<TerrainLod>(terrain).unwrap().pending() {
                break;
            }
            assert!(start.elapsed().as_secs() < 20);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        app.world_mut().entity_mut(root).remove::<Deformation>();
        app.update();
        assert!((original - sample(&app)).abs() < 2e-6);
    }

    #[test]
    fn collision_patch_rejects_unresolvable_oblique_grid() {
        let base = World::default().sampler(Body::Moon);
        let layer = Deformation::default();
        let frame = Quat::from_rotation_arc(Vec3::Z, Vec3::ONE.normalize());
        assert!(layer.collision_patch(&base, frame, 1e-6, 256).is_none());
        assert!(layer.collision_patch(&base, frame, 1e-6, 2).is_some());
        assert!(layer.collision_patch(&base, frame, 0.001, 32).is_some());
    }

    #[test]
    fn collision_patch_resolves_floor_and_lip_at_a_pole() {
        use bevy::mesh::Indices;
        let mut layer = Deformation::default();
        let base = World::default().sampler(Body::Moon);
        let frame = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        assert!(layer.impact(Impact {
            center: Dir3::Y,
            ..HIT
        }));
        let patch = layer
            .collision_patch(&base, frame, 2. * HIT.radius, 16)
            .unwrap();
        let points = patch
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        for (col, offset) in [(8, -HIT.depth), (12, HIT.depth * 0.19), (16, 0.)] {
            let p = Vec3::from(points[8 * 17 + col]);
            let d = Dir3::new(p).unwrap();
            assert!((p.length() - base.radius(d) - offset).abs() < 1e-6);
        }
        let Some(Indices::U32(ids)) = patch.indices() else {
            panic!()
        };
        for tri in ids.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| Vec3::from(points[i as usize]));
            assert!((b - a).cross(c - a).dot(a) > 0.);
        }
        assert!(layer.collision_patch(&base, frame, 0., 16).is_none());
    }

    #[test]
    fn packed_hash_matches_physics_across_cells_with_canopy() {
        let mut layer = Deformation::default();
        for i in -4..=4 {
            assert!(layer.impact(Impact {
                center: at(i as f32 * 0.008),
                radius: 0.012,
                ..HIT
            }));
        }
        let mut buf = vec![0.25; 256 * 256];
        layer.pack(&mut buf);
        let start = buf[256 * 256] as usize;
        for j in -400..400 {
            let d = *at(j as f32 * 0.0001);
            let k = ((d * buf[256 * 256 + 1]).floor() + 32768.).as_uvec3();
            let h = k.x.wrapping_mul(73856093)
                ^ k.y.wrapping_mul(19349663)
                ^ k.z.wrapping_mul(83492791);
            let i = start + 7 + (h & buf[start] as u32) as usize;
            let sum = buf[buf[i] as usize..buf[i + 1] as usize]
                .iter()
                .map(|&id| {
                    let a = id as usize;
                    let center = Vec3::from_slice(&buf[a..a + 3]);
                    let r = d.distance(center) / buf[a + 3];
                    let t = ((r - 1.) / 0.6).clamp(0., 1.);
                    buf[a + 4]
                        * (0.19 * (1. - t * t * (3. - 2. * t))
                            - 1.19 * (1. - r * r).max(0.).powi(2))
                })
                .sum::<f32>();
            assert_eq!(sum, layer.craters.offset(d));
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "manual CPU timings"]
fn profile_deformation() {
    use std::{hint::black_box, time::Instant};
    let base = crate::World::default().sampler(crate::Body::Moon);
    let mut layer = Deformation::default();
    let point = |i: usize| {
        Dir3::new(Vec3::new(
            (i % 32) as f32 * 0.001,
            (i / 32) as f32 * 0.001,
            1.,
        ))
        .unwrap()
    };
    for i in 0..1024 {
        let center = point(i);
        assert!(layer.impact(Impact {
            center,
            radius: 0.0004,
            depth: 0.00008
        }));
        for s in [-1., 1.] {
            let to = Dir3::new(*center + Vec3::X * s * 0.0002).unwrap();
            assert!(layer.track(center, to, 0.00008, 0.));
        }
    }
    for enabled in [false, true] {
        let start = Instant::now();
        for i in 0..100000 {
            let d = point(i % 1024);
            black_box(if enabled {
                layer.site(&base, d)
            } else {
                base.site(d)
            });
        }
        println!(
            "modified {enabled}, ns per bed sample {:.0}",
            start.elapsed().as_nanos() as f64 / 100000.
        );
    }
    let start = Instant::now();
    let mut packet = vec![];
    for _ in 0..100 {
        packet.clear();
        layer.pack(black_box(&mut packet));
        layer.pack_tracks(black_box(&mut packet));
    }
    println!(
        "packet {} bytes, {:.1} us per rebuild",
        packet.len() * 4,
        start.elapsed().as_secs_f64() * 1e4
    );
}

#[cfg(test)]
#[test]
#[ignore = "release scale check at both history limits"]
fn profile_full_histories() {
    use std::{hint::black_box, time::Instant};
    let mut layer = Deformation::default();
    let point = |x: f32, y: f32| Dir3::new(Vec3::new(x, y, 1.)).unwrap();
    for i in 0..MAX_IMPACTS {
        let x = (i % 256) as f32 * 0.001;
        let y = (i / 256) as f32 * 0.001;
        let center = point(x, y);
        assert!(layer.impact(Impact {
            center,
            radius: 0.00038,
            depth: 0.00008
        }));
    }
    for i in 0..MAX_TRACKS {
        let x = (i % 256) as f32 * 0.0001;
        let y = (i / 256) as f32 * 0.00016;
        assert!(layer.track(point(x, y), point(x + 0.0001, y), 0.00005, x));
    }
    let start = Instant::now();
    let mut static_data = vec![];
    layer.pack(&mut static_data);
    println!(
        "{} impacts, {} bytes, {:?} to pack",
        MAX_IMPACTS,
        static_data.len() * 4,
        start.elapsed()
    );
    let mut live = vec![];
    let start = Instant::now();
    for _ in 0..50 {
        live.clear();
        layer.pack_tracks(black_box(&mut live));
    }
    println!(
        "{} tracks, {} bytes, {:?} per tread rebuild",
        MAX_TRACKS,
        live.len() * 4,
        start.elapsed() / 50
    );
    for packet in [&static_data, &live] {
        assert!(packet.len() < 1 << 24);
        let header = packet[0] as usize;
        assert_eq!(
            packet[header + 8 + packet[header] as usize] as usize,
            packet.len()
        );
    }
}
