//! Persistent changes are independent of both cell residency and presentation.
use super::{Candidate, Cell, Layer, N, Rejection, Slot, VERSION, generate_radii, mix};
use crate::{Body, World};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Immutable generation parameters. Clone into a worker to generate a batch.
#[derive(Clone, Debug)]
pub struct PopulationRecipe {
    seed: u32,
    body: u32,
    layers: Vec<Layer>,
    fingerprint: u64,
}

impl PopulationRecipe {
    /// Include every caller-defined rule, permanent reserve and asset footprint
    /// in `rules_revision`. Change it whenever those inputs change.
    /// Runtime clearing, rendering quality and mesh subdivision are excluded.
    pub fn new(
        world: &World,
        kind: Body,
        body: u32,
        radius: f32,
        layers: &[Layer],
        rules_revision: u64,
    ) -> Self {
        assert!(radius.is_finite() && radius > 0.);
        let p = &world.profile;
        // Increment when changes to the terrain or hydrology alter eligibility.
        const SURFACE_VERSION: u32 = 1;
        let fields = [
            VERSION,
            SURFACE_VERSION,
            N as u32,
            world.seed,
            body,
            kind as u32,
            radius.to_bits(),
            world.sea_level.to_bits(),
            world.impacts,
            p.terrain as u32,
            p.frequency.to_bits(),
            p.relief.to_bits(),
            p.roughness.to_bits(),
            p.moisture.to_bits(),
            p.temperature.to_bits(),
            p.water.runoff.to_bits(),
            p.physics.radius().to_bits(),
            layers.len() as u32,
        ];
        let fingerprint = fields
            .into_iter()
            .chain(
                layers
                    .iter()
                    .flat_map(|l| [l.key, u32::from(l.slots), l.max_radius.to_bits()]),
            )
            .fold(mix(rules_revision), |s, x| mix(s ^ u64::from(x)));
        Self {
            seed: world.seed,
            body,
            layers: layers.to_vec(),
            fingerprint,
        }
    }

    /// Stable compatibility key for saved application data associated with slots.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// Generate complete cells, including empty ones. The callback and world
    /// must correspond to this recipe. Report rejected owner slots separately.
    pub fn batch<E>(
        &self,
        cells: &[Cell],
        evaluate: impl Fn(Candidate) -> Result<super::Placement, E>,
        mut rejected: impl FnMut(Candidate, Rejection<E>),
    ) -> ScatterBatch {
        let mut records: BTreeMap<Cell, Vec<Record>> =
            cells.iter().map(|&cell| (cell, Vec::new())).collect();
        for (candidate, result) in
            generate_radii(self.seed, self.body, cells, &self.layers, evaluate)
        {
            match result {
                Ok(p) => records.get_mut(&candidate.id.cell).unwrap().push(Record {
                    candidate,
                    radius: p.radius,
                    collision: p.collision_radius,
                }),
                Err(reason) => rejected(candidate, reason),
            }
        }
        ScatterBatch {
            fingerprint: self.fingerprint,
            records,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Record {
    candidate: Candidate,
    radius: f32,
    collision: f32,
}

/// Completed worker result. Contains no simulation or rendering state.
pub struct ScatterBatch {
    fingerprint: u64,
    records: BTreeMap<Cell, Vec<Record>>,
}

/// Failure to load changes. A failed restore leaves existing state intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreError {
    /// The body or generation inputs changed. The host must migrate explicitly.
    Incompatible,
    /// Unknown format, truncated data, duplicate or invalid slot, or bad checksum.
    Invalid,
}

/// One body's headless population. Retain simulation cells independently of
/// visibility. All spatial query distances are fractions of nominal radius.
pub struct Population {
    recipe: PopulationRecipe,
    cells: BTreeMap<Cell, Vec<Record>>,
    removed: BTreeSet<Slot>,
    zones: BTreeMap<u64, (Dir3, f32, Option<u32>)>,
    max_radius: f32,
}

fn overlaps(a: Dir3, b: Dir3, r: f32) -> bool {
    r >= std::f32::consts::PI || a.distance_squared(*b) <= (2. * (0.5 * r).sin()).powi(2)
}

impl Population {
    /// Start with no resident cells or changes.
    pub fn new(recipe: PopulationRecipe) -> Self {
        let max_radius = recipe
            .layers
            .iter()
            .map(|l| l.max_radius)
            .fold(0., f32::max);
        Self {
            recipe,
            cells: BTreeMap::new(),
            removed: BTreeSet::new(),
            zones: BTreeMap::new(),
            max_radius,
        }
    }

    /// Replace whole cells. A result from a different recipe is never installed.
    pub fn install(&mut self, batch: ScatterBatch) -> Result<(), RestoreError> {
        if batch.fingerprint != self.recipe.fingerprint {
            return Err(RestoreError::Incompatible);
        }
        self.cells.extend(batch.records);
        Ok(())
    }

    /// Evict generated data only. Removals and zones survive.
    pub fn unload(&mut self, cell: Cell) {
        self.cells.remove(&cell);
    }

    /// Distinguish missing simulation data from a generated empty cell.
    pub fn loaded(&self, cell: Cell) -> bool {
        self.cells.contains_key(&cell)
    }

    /// All resident records before runtime changes. IDs are independent of
    /// the load order. Use [`Self::get`] to check a tracked object's live state.
    pub fn generated(&self) -> impl Iterator<Item = Candidate> + '_ {
        self.cells.values().flatten().map(|r| r.candidate)
    }

    fn live(&self, r: &Record) -> bool {
        !self.removed.contains(&r.candidate.id)
            && !self.zones.values().any(|&(d, radius, layer)| {
                layer.is_none_or(|l| l == r.candidate.id.layer)
                    && overlaps(d, r.candidate.direction, radius + r.radius)
            })
    }

    /// Return an active resident object. No camera or render entity is required.
    pub fn get(&self, id: Slot) -> Option<Candidate> {
        let cell = self.cells.get(&id.cell)?;
        let i = cell.binary_search_by_key(&id, |r| r.candidate.id).ok()?;
        self.live(&cell[i]).then_some(cell[i].candidate)
    }

    /// All cells needed for a complete footprint query including border objects.
    pub fn required_cells(&self, center: Dir3, radius: f32) -> Vec<Cell> {
        assert!(radius.is_finite() && radius >= 0.);
        Cell::covering(center, radius + self.max_radius)
    }

    /// Active resident objects whose exclusion discs touch the query cap.
    /// For authoritative queries load [`Self::required_cells`] first.
    pub fn nearby(&self, center: Dir3, radius: f32) -> impl Iterator<Item = Candidate> + '_ {
        self.required_cells(center, radius)
            .into_iter()
            .filter_map(|key| self.cells.get(&key))
            .flatten()
            .filter(move |r| {
                overlaps(center, r.candidate.direction, radius + r.radius) && self.live(r)
            })
            .map(|r| r.candidate)
    }

    /// Live resident blockers intersecting the supplied cap, with physical
    /// radii in radians. Load required_cells before authoritative queries.
    pub fn blockers(
        &self,
        center: Dir3,
        radius: f32,
    ) -> impl Iterator<Item = (Candidate, f32)> + '_ {
        self.required_cells(center, radius)
            .into_iter()
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .filter(move |r| {
                r.collision > 0.
                    && overlaps(center, r.candidate.direction, radius + r.collision)
                    && self.live(r)
            })
            .map(|r| (r.candidate, r.collision))
    }

    /// Versioned exact-bit digest of accepted base records before gameplay.
    /// None means unloaded. Compare matching recipe fingerprints first.
    /// This diagnoses drift, including tiny float differences. Game-specific
    /// transforms and runtime changes need their own synchronization.
    pub fn cell_checksum(&self, cell: Cell) -> Option<u64> {
        let records = self.cells.get(&cell)?;
        let mut bytes = b"BPCELL01".to_vec();
        bytes.extend(self.recipe.fingerprint.to_le_bytes());
        bytes.extend(cell.key().to_le_bytes());
        for r in records {
            let c = r.candidate;
            bytes.extend(c.id.layer.to_le_bytes());
            bytes.extend(c.id.index.to_le_bytes());
            for v in [
                c.direction.x,
                c.direction.y,
                c.direction.z,
                c.yaw,
                c.size,
                c.variant,
                r.radius,
                r.collision,
            ] {
                bytes.extend(v.to_le_bytes());
            }
        }
        Some(checksum(&bytes))
    }

    fn valid_slot(&self, id: Slot) -> bool {
        id.body == self.recipe.body
            && Cell::from_key(id.cell.key()).is_some()
            && self
                .recipe
                .layers
                .iter()
                .any(|l| l.key == id.layer && id.index < l.slots)
    }

    /// Record a trusted host event even before cell generation or under a
    /// clearance. Returns false for duplicates. Validate gameplay on the host,
    /// since a structurally valid slot may have failed placement.
    pub fn apply_removal(&mut self, fingerprint: u64, id: Slot) -> Result<bool, RestoreError> {
        if fingerprint != self.recipe.fingerprint {
            return Err(RestoreError::Incompatible);
        }
        if !self.valid_slot(id) {
            return Err(RestoreError::Invalid);
        }
        Ok(self.removed.insert(id))
    }

    /// Suppress a live slot permanently without rerolling any neighbours.
    pub fn remove(&mut self, id: Slot) -> bool {
        self.get(id).is_some() && self.removed.insert(id)
    }

    /// Explicitly undo a permanent removal, including in unloaded cells.
    pub fn restore_slot(&mut self, id: Slot) -> bool {
        self.removed.remove(&id)
    }

    /// Add or move a temporary clearance disc keyed by a host object ID.
    /// Recreate these from live buildings after loading a save.
    pub fn exclude(&mut self, key: u64, center: Dir3, radius: f32) {
        assert!(radius.is_finite() && radius >= 0.);
        self.zones.insert(key, (center, radius, None));
    }

    /// Restrict a temporary clearance to one layer. Keys share the same
    /// namespace as exclude. Other layers retain their blockers.
    pub fn exclude_layer(&mut self, key: u64, layer: u32, center: Dir3, radius: f32) {
        assert!(radius.is_finite() && radius >= 0.);
        self.zones.insert(key, (center, radius, Some(layer)));
    }

    /// Remove one clearance. Other overlapping clearances still apply.
    pub fn include(&mut self, key: u64) -> bool {
        self.zones.remove(&key).is_some()
    }

    /// Encode sorted permanent removals for inclusion in the host's save.
    /// Temporary zones and unchanged generated objects are omitted.
    pub fn save_changes(&self) -> Vec<u8> {
        let mut bytes = b"BPSCAT01".to_vec();
        bytes.extend(self.recipe.fingerprint.to_le_bytes());
        for id in &self.removed {
            bytes.extend(id.layer.to_le_bytes());
            bytes.extend(id.cell.key().to_le_bytes());
            bytes.extend(id.index.to_le_bytes());
        }
        bytes.extend(checksum(&bytes).to_le_bytes());
        bytes
    }

    /// Validate the entire save before replacing permanent removals. Preserves
    /// resident data and the current temporary exclusions.
    pub fn load_changes(&mut self, bytes: &[u8]) -> Result<(), RestoreError> {
        use RestoreError::*;
        if bytes.len() < 24 || !bytes.len().is_multiple_of(8) || &bytes[..8] != b"BPSCAT01" {
            return Err(Invalid);
        }
        let (payload, check) = bytes.split_at(bytes.len() - 8);
        if checksum(payload).to_le_bytes() != check {
            return Err(Invalid);
        }
        if payload[8..16] != self.recipe.fingerprint.to_le_bytes() {
            return Err(Incompatible);
        }
        let mut removed = BTreeSet::new();
        for entry in payload[16..].as_chunks::<8>().0 {
            let layer = u32::from_le_bytes(entry[..4].try_into().unwrap());
            let cell = u16::from_le_bytes([entry[4], entry[5]]);
            let index = u16::from_le_bytes([entry[6], entry[7]]);
            let id = Slot {
                body: self.recipe.body,
                layer,
                cell: Cell::from_key(cell).ok_or(Invalid)?,
                index,
            };
            if !self.valid_slot(id) || !removed.insert(id) {
                return Err(Invalid);
            }
        }
        self.removed = removed;
        Ok(())
    }
}

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |s, &b| {
        (s ^ u64::from(b)).wrapping_mul(0x100000001b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scatter::Placement;
    fn recipe(rev: u64) -> PopulationRecipe {
        PopulationRecipe::new(
            &World::default(),
            Body::Planet,
            13,
            100.,
            &[Layer {
                key: 3,
                slots: 24,
                max_radius: 0.001,
            }],
            rev,
        )
    }
    fn batch(r: &PopulationRecipe, cells: &[Cell]) -> ScatterBatch {
        r.batch(
            cells,
            |_| {
                Ok::<_, ()>(Placement {
                    radius: 0.001,
                    collision_radius: 0.0004,
                    density: 1.,
                })
            },
            |_, _| {},
        )
    }
    #[test]
    fn trusted_removal_and_restore_do_not_require_local_sampling() {
        let r = recipe(1);
        let id = (0..24)
            .map(|index| Slot {
                body: 13,
                layer: 3,
                cell: Cell(0),
                index,
            })
            .find(|id| id.sample(r.seed).is_none())
            .unwrap();
        let mut pop = Population::new(r.clone());
        assert_eq!(pop.apply_removal(r.fingerprint(), id), Ok(true));
        let mut restored = Population::new(r.clone());
        restored.load_changes(&pop.save_changes()).unwrap();
        assert_eq!(restored.apply_removal(r.fingerprint(), id), Ok(false));
    }

    #[test]
    fn remote_changes_and_base_digests_are_independent() {
        let r = recipe(1);
        let cells = [Cell::containing(Dir3::X), Cell::containing(Dir3::Y)];
        let mut host = Population::new(r.clone());
        host.install(batch(&r, &cells)).unwrap();
        let [a, b] = [
            host.generated().next().unwrap(),
            host.generated().nth(1).unwrap(),
        ];
        let mut peer = Population::new(r.clone());
        let fp = r.fingerprint();
        assert_eq!(Cell::from_key(a.id.cell.key()), Some(a.id.cell));
        assert_eq!(Cell::from_key(u16::MAX), None);
        assert_eq!(peer.cell_checksum(a.id.cell), None);
        for id in [
            Slot { body: 99, ..a.id },
            Slot { layer: 99, ..a.id },
            Slot { index: 99, ..a.id },
        ] {
            assert_eq!(peer.apply_removal(fp, id), Err(RestoreError::Invalid));
        }
        assert_eq!(
            peer.apply_removal(fp ^ 1, a.id),
            Err(RestoreError::Incompatible)
        );
        assert_eq!(peer.apply_removal(fp, a.id), Ok(true));
        assert_eq!(peer.apply_removal(fp, a.id), Ok(false));
        for cell in cells.into_iter().rev() {
            peer.install(batch(&r, &[cell])).unwrap();
            assert_eq!(host.cell_checksum(cell), peer.cell_checksum(cell));
        }
        peer.exclude_layer(1, 99, b.direction, 0.01);
        assert!(peer.get(b.id).is_some());
        peer.exclude_layer(1, b.id.layer, b.direction, 0.01);
        assert!(peer.get(b.id).is_none());
        assert!(peer.apply_removal(fp, b.id).unwrap());
        peer.include(1);
        let saved = peer.save_changes();
        peer.unload(b.id.cell);
        peer.load_changes(&saved).unwrap();
        peer.install(batch(&r, &cells)).unwrap();
        for c in [a, b] {
            assert!(peer.get(c.id).is_none());
            assert!(peer.blockers(c.direction, 0.).next().is_none());
            assert_eq!(host.cell_checksum(c.id.cell), peer.cell_checksum(c.id.cell));
        }
        peer.install(r.batch(
            &cells,
            |_| {
                Ok::<_, ()>(Placement {
                    radius: 0.001,
                    collision_radius: 0.,
                    density: 1.,
                })
            },
            |_, _| {},
        ))
        .unwrap();
        assert_ne!(host.cell_checksum(a.id.cell), peer.cell_checksum(a.id.cell));
        assert!(peer.blockers(a.direction, 0.1).next().is_none());
    }

    #[test]
    fn permanent_and_temporary_changes_survive_rebuild() {
        let r = recipe(1);
        let mut pop = Population::new(r.clone());
        let cells = pop.required_cells(Dir3::Y, 0.01);
        pop.install(batch(&r, &cells)).unwrap();
        let initial: Vec<_> = pop.generated().collect();
        let [tree, rock] = [initial[0], initial[1]];
        assert!(pop.remove(tree.id));
        assert!(!pop.remove(tree.id));
        let saved = pop.save_changes();
        for id in [111, 222] {
            pop.exclude(id, rock.direction, 0.0001);
        }
        pop.include(111);
        assert_eq!(pop.get(rock.id), None);
        assert_eq!(saved, pop.save_changes());
        for &c in &cells {
            pop.unload(c);
            assert!(!pop.loaded(c));
        }
        pop.install(batch(&r, &cells)).unwrap();
        assert_eq!(pop.generated().collect::<Vec<_>>(), initial);
        assert!(pop.get(rock.id).is_none());
        pop.include(222);
        assert_eq!(pop.get(rock.id), Some(rock));
        assert!(pop.nearby(tree.direction, 0.).next().is_none());
        let mut restored = Population::new(r.clone());
        restored.load_changes(&saved).unwrap();
        restored.install(batch(&r, &cells)).unwrap();
        assert_eq!(restored.save_changes(), saved);
        for &c in &initial {
            assert_eq!(restored.get(c.id), pop.get(c.id));
        }
        assert!(restored.restore_slot(tree.id));
        assert_eq!(restored.nearby(tree.direction, 0.).next(), Some(tree));
    }

    #[test]
    fn wrong_version_corruption_and_stale_jobs_are_atomic() {
        let r = recipe(1);
        let cells = [Cell::containing(Dir3::X)];
        let mut pop = Population::new(r.clone());
        pop.install(batch(&r, &cells)).unwrap();
        let id = pop.generated().next().unwrap().id;
        pop.remove(id);
        let original = pop.save_changes();
        let mut bad = original.clone();
        bad[17] ^= 1;
        assert_eq!(pop.load_changes(&bad), Err(RestoreError::Invalid));
        assert_eq!(
            pop.load_changes(&original[..20]),
            Err(RestoreError::Invalid)
        );
        let other = recipe(2);
        assert_eq!(
            pop.install(batch(&other, &cells)),
            Err(RestoreError::Incompatible)
        );
        assert_eq!(
            pop.load_changes(&Population::new(other).save_changes()),
            Err(RestoreError::Incompatible)
        );
        assert_eq!(original, pop.save_changes());
    }

    #[test]
    fn queries_include_footprints_across_cube_seams() {
        let r = recipe(1);
        let mut pop = Population::new(r.clone());
        let d = Dir3::new(Vec3::ONE).unwrap();
        let cells = pop.required_cells(d, 0.025);
        pop.install(batch(&r, &cells)).unwrap();
        let found: Vec<_> = pop.nearby(d, 0.025).collect();
        // Independently enumerate a generous square at the +++ corner of
        // each positive face. Do not use the query cover for the oracle.
        let mut oracle = Population::new(r.clone());
        let mut region = Vec::new();
        for face in [0, 2, 4] {
            for x in N - 5..N {
                for y in N - 5..N {
                    region.push(Cell::new(face, x, y));
                }
            }
        }
        oracle.install(batch(&r, &region)).unwrap();
        let reference: Vec<_> = oracle
            .generated()
            .filter(|c| d.cross(*c.direction).length().atan2(d.dot(*c.direction)) <= 0.026)
            .collect();
        assert_eq!(found, reference);
        assert!(found.len() > 10);
        let blockers: Vec<_> = pop.blockers(d, 0.025).map(|(c, _)| c).collect();
        let expected: Vec<_> = oracle
            .generated()
            .filter(|c| d.cross(*c.direction).length().atan2(d.dot(*c.direction)) <= 0.0254)
            .collect();
        assert_eq!(blockers, expected);
        let c = found[0];
        let edge = Dir3::new(*c.direction + c.direction.any_orthonormal_vector() * 0.0007).unwrap();
        assert!(pop.nearby(edge, 0.).any(|x| x.id == c.id));
        assert!(pop.blockers(edge, 0.).next().is_none());
        pop.exclude(10, d, 0.025);
        assert_eq!(pop.nearby(d, 0.025).count(), 0);
        pop.exclude(10, Dir3::NEG_X, 0.025);
        assert_eq!(pop.nearby(d, 0.025).collect::<Vec<_>>(), reference);
    }
}
