//! Deterministic placement primitives for spherical terrain. No renderer, game
//! state or global random stream is involved. See the `scattering` example for
//! a caller that supplies habitat rules and maps accepted slots to assets.
mod population;
use bevy::prelude::*;
pub use population::{Population, PopulationRecipe, RestoreError, ScatterBatch};
use std::{
    collections::{BTreeSet, HashMap},
    f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU},
};

/// Include this in the save fingerprint alongside the terrain and layer settings.
pub const VERSION: u32 = 2;
// Keep v1 random streams stable when only placement rules change.
const STREAM_VERSION: u32 = 1;
const N: u8 = 64;
const STEP: f32 = FRAC_PI_2 / N as f32;

/// Equal-angle cube face cell. Its numeric key is independent of mesh refinement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell(u16);

fn direction(face: u8, u: f32, v: f32) -> Dir3 {
    let p = match face {
        0 => Vec3::new(1., u, v),
        1 => Vec3::new(-1., u, v),
        2 => Vec3::new(u, 1., v),
        3 => Vec3::new(u, -1., v),
        4 => Vec3::new(u, v, 1.),
        _ => Vec3::new(u, v, -1.),
    };
    Dir3::new(p).unwrap()
}

fn tangent(i: f32) -> f32 {
    (i * STEP - FRAC_PI_4).tan()
}

impl Cell {
    fn new(face: u8, x: u8, y: u8) -> Self {
        Self((face as u16 * N as u16 + y as u16) * N as u16 + x as u16)
    }
    /// Stable cell number within this generator version.
    pub fn key(self) -> u16 {
        self.0
    }
    /// Decode a saved or replicated cell key after matching recipe versions.
    pub fn from_key(key: u16) -> Option<Self> {
        (key < 6 * u16::from(N).pow(2)).then_some(Self(key))
    }
    fn parts(self) -> (u8, u8, u8) {
        let row = self.0 / N as u16;
        (
            (row / N as u16) as u8,
            (self.0 % N as u16) as u8,
            (row % N as u16) as u8,
        )
    }
    /// Cell containing a body-local direction. Face ties have one owner.
    pub fn containing(d: Dir3) -> Self {
        let axis = d.abs().max_position();
        let (u, v) = match axis {
            0 => (d.y, d.z),
            1 => (d.x, d.z),
            _ => (d.x, d.y),
        };
        let coordinate = |q: f32| (((q / d[axis].abs()).atan() + FRAC_PI_4) / STEP) as u8;
        Self::new(
            axis as u8 * 2 + u8::from(d[axis] < 0.),
            coordinate(u).min(N - 1),
            coordinate(v).min(N - 1),
        )
    }
    /// Radial direction through the cell centre.
    pub fn center(self) -> Dir3 {
        let (face, x, y) = self.parts();
        direction(face, tangent(x as f32 + 0.5), tangent(y as f32 + 0.5))
    }
    /// Conservative cover of a spherical cap, including face seams and corners.
    /// Radius is arc length in nominal radii (radians).
    pub fn covering(center: Dir3, radius: f32) -> Vec<Self> {
        let mut stack: Vec<_> = (0..6).map(|face| (face, 0u8, 0u8, N)).collect();
        let mut cells = Vec::new();
        while let Some((face, x, y, n)) = stack.pop() {
            let mid = |i: u8| tangent(i as f32 + n as f32 * 0.5);
            let d = direction(face, mid(x), mid(y));
            // Each face-angle derivative has length <= 1. Walking both
            // half-widths therefore bounds the arc to any point in this box.
            if d.distance(*center) > radius.max(0.) + STEP * n as f32 + 1e-6 {
                continue;
            }
            if n == 1 {
                cells.push(Self::new(face, x, y));
                continue;
            }
            let h = n / 2;
            for i in [x, x + h] {
                for j in [y, y + h] {
                    stack.push((face, i, j, h));
                }
            }
        }
        cells.sort_unstable();
        cells
    }
}

/// Permanent identity within one world. Slots are assigned before any filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Slot {
    /// Stable game-assigned body key.
    pub body: u32,
    /// Permanent layer key, independent of layer ordering.
    pub layer: u32,
    /// Owner cell.
    pub cell: Cell,
    /// Original slot in this cell.
    pub index: u16,
}

/// Stateless random values for one area-corrected sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    /// Save identity.
    pub id: Slot,
    /// Body-local direction.
    pub direction: Dir3,
    /// Uniform angle around local up in radians.
    pub yaw: f32,
    /// Independent unit draw for size.
    pub size: f32,
    /// Independent unit draw for the asset variant.
    pub variant: f32,
    /// Independent unit draw for visual thinning.
    pub display_rank: f32,
    priority: u64,
    density_draw: f32,
}

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

impl Slot {
    fn sample(self, seed: u32) -> Option<Candidate> {
        let key = [
            STREAM_VERSION,
            seed,
            self.body,
            self.layer,
            self.cell.0 as u32,
            self.index as u32,
        ]
        .into_iter()
        .fold(0u64, |k, v| mix(k ^ u64::from(v)));
        let draw = |stream: u64| (mix(key ^ stream) >> 40) as f32 / 16777216.;
        let (face, x, y) = self.cell.parts();
        // Leave room for rounding through tangent, normalization and atan
        // even next to the last column of a face (where 63 + draw can be 64).
        let interior = |i: u8, t: f32| tangent(i as f32 + t.clamp(0.0001, 0.9999));
        let u = interior(x, draw(1));
        let v = interior(y, draw(2));
        let q = 1. + u * u + v * v;
        // Jacobian of the equal-angle projection, relative to the face centre.
        if draw(3) >= (1. + u * u) * (1. + v * v) / (q * q.sqrt()) {
            return None;
        }
        Some(Candidate {
            id: self,
            direction: direction(face, u, v),
            yaw: TAU * draw(4),
            size: draw(5),
            variant: draw(6),
            display_rank: draw(7),
            priority: mix(key ^ 8),
            density_draw: draw(9),
        })
    }
}

/// One pass. Earlier layers take precedence over later ones.
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    /// Unique, persistent key.
    pub key: u32,
    /// Raw candidates per cell, before area correction.
    pub slots: u16,
    /// Maximum possible exclusion radius, including scale, in nominal radii.
    pub max_radius: f32,
}

/// Result of the caller's permanent site checks.
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    /// Exclusion radius in nominal radii. Pair spacing is the sum of radii.
    pub radius: f32,
    /// Unit collision disc in radians, zero for decoration. Must fit inside spacing.
    pub collision_radius: f32,
    /// Probability of keeping a spacing survivor, in `[0, 1]`.
    pub density: f32,
}

/// The stage at which a candidate was removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection<E> {
    /// Caller-supplied habitat or physical veto.
    Site(E),
    /// Invalid exclusion radius or density.
    Invalid,
    /// Too close to an accepted object in an earlier layer.
    EarlierLayer,
    /// Lost the local priority comparison.
    Spacing,
    /// Passed spacing but failed the independent density draw.
    Density,
}

type Buckets = HashMap<IVec3, Vec<(Candidate, f32)>>;
fn blocked(buckets: &Buckets, c: Candidate, r: f32, width: f32, ranked: bool) -> bool {
    let cell = (*c.direction / width).floor().as_ivec3();
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                if let Some(items) = buckets.get(&(cell + IVec3::new(x, y, z))) {
                    for &(other, radius) in items {
                        if ranked && (other.priority, other.id) >= (c.priority, c.id) {
                            continue;
                        }
                        // Compare chord lengths equivalent to the requested arc spacing.
                        let chord = 2. * ((r + radius) * 0.5).sin();
                        if c.direction.distance_squared(*other.direction) < chord * chord {
                            return true;
                        }
                    }
                }
            }
        }
    }
    false
}

/// Evaluate a batch of cells plus a private border. Results include diagnostic
/// rejections for the requested cells only, sorted by permanent identity.
/// Supply a pure callback using immutable world data. Cache or parallelise
/// batches freely. A change in camera or batch order cannot affect the result.
///
/// # Panics
/// Layer keys must be distinct and maximum radii in (0, π/2].
pub fn generate<E>(
    seed: u32,
    body: u32,
    cells: &[Cell],
    layers: &[Layer],
    evaluate: impl Fn(Candidate) -> Result<Placement, E>,
) -> Vec<(Candidate, Result<(), Rejection<E>>)> {
    generate_radii(seed, body, cells, layers, evaluate)
        .into_iter()
        .map(|(c, r)| (c, r.map(|_| ())))
        .collect()
}

fn generate_radii<E>(
    seed: u32,
    body: u32,
    cells: &[Cell],
    layers: &[Layer],
    evaluate: impl Fn(Candidate) -> Result<Placement, E>,
) -> Vec<(Candidate, Result<Placement, Rejection<E>>)> {
    let owners: BTreeSet<_> = cells.iter().copied().collect();
    let mut keys = BTreeSet::new();
    let mut width = 1e-6f32;
    for l in layers {
        assert!(keys.insert(l.key) && l.max_radius > 0. && l.max_radius <= FRAC_PI_2);
        width = width.max(2. * l.max_radius);
    }
    // A decision reads one same-layer neighbour, which may itself depend on
    // an earlier layer. Two spacing distances per layer bound the entire chain.
    let mut region = owners.clone();
    for c in &owners {
        region.extend(Cell::covering(
            c.center(),
            STEP + 2. * width * layers.len() as f32,
        ));
    }
    let mut earlier = Buckets::new();
    let mut output = Vec::new();
    for layer in layers {
        let mut eligible = Buckets::new();
        let mut pending = Vec::new();
        for &cell in &region {
            for index in 0..layer.slots {
                let id = Slot {
                    body,
                    layer: layer.key,
                    cell,
                    index,
                };
                let Some(c) = id.sample(seed) else {
                    continue;
                };
                let result = match evaluate(c) {
                    Err(e) => Err(Rejection::Site(e)),
                    Ok(p)
                        if !(0.0..=layer.max_radius).contains(&p.radius)
                            || !(0.0..=p.radius).contains(&p.collision_radius)
                            || !(0.0..=1.).contains(&p.density) =>
                    {
                        Err(Rejection::Invalid)
                    }
                    Ok(p) if blocked(&earlier, c, p.radius, width, false) => {
                        Err(Rejection::EarlierLayer)
                    }
                    Ok(p) => {
                        eligible
                            .entry((*c.direction / width).floor().as_ivec3())
                            .or_default()
                            .push((c, p.radius));
                        pending.push((c, p));
                        continue;
                    }
                };
                if owners.contains(&cell) {
                    output.push((c, result));
                }
            }
        }
        for (c, p) in pending {
            let result = if blocked(&eligible, c, p.radius, width, true) {
                Err(Rejection::Spacing)
            } else if c.density_draw >= p.density {
                Err(Rejection::Density)
            } else {
                earlier
                    .entry((*c.direction / width).floor().as_ivec3())
                    .or_default()
                    .push((c, p.radius));
                Ok(p)
            };
            if owners.contains(&c.id.cell) {
                output.push((c, result));
            }
        }
    }
    output.sort_unstable_by_key(|(c, _)| c.id);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    const LAYERS: [Layer; 2] = [
        Layer {
            key: 12,
            slots: 24,
            max_radius: 0.0025,
        },
        Layer {
            key: 7,
            slots: 18,
            max_radius: 0.0015,
        },
    ];
    fn radius(c: Candidate) -> f32 {
        (if c.id.layer == 12 { 0.0025 } else { 0.0015 }) * (0.7 + 0.3 * c.size)
    }
    fn place(c: Candidate) -> Result<Placement, ()> {
        Ok(Placement {
            radius: radius(c),
            collision_radius: 0.,
            density: 0.85,
        })
    }
    #[test]
    fn rounded_face_edge_stays_in_its_owner() {
        let slot = Slot {
            body: 1,
            layer: 12,
            cell: Cell(18751),
            index: 310,
        };
        assert_eq!(
            Cell::containing(slot.sample(42).unwrap().direction),
            slot.cell
        );
        for key in 0..6 * u16::from(N).pow(2) {
            let id = Slot {
                cell: Cell(key),
                ..slot
            };
            if let Some(c) = id.sample(42) {
                assert_eq!(Cell::containing(c.direction), id.cell);
            }
        }
    }

    #[test]
    fn independent_batches_match_at_all_edges_and_corners() {
        let mut seams = 0;
        for x in -1i32..=1 {
            for y in -1i32..=1 {
                for z in -1i32..=1 {
                    let axes = x.abs() + y.abs() + z.abs();
                    if axes < 2 {
                        continue;
                    }
                    seams += 1;
                    let d = Dir3::new(IVec3::new(x, y, z).as_vec3()).unwrap();
                    let cells = Cell::covering(d, 0.001);
                    let faces: BTreeSet<_> = cells.iter().map(|c| c.parts().0).collect();
                    assert_eq!(faces.len(), axes as usize);
                    let together = generate(42, 1, &cells, &LAYERS, place);
                    let mut separate: Vec<_> = cells
                        .iter()
                        .rev()
                        .flat_map(|c| generate(42, 1, &[*c], &LAYERS, place))
                        .collect();
                    separate.sort_by_key(|(c, _)| c.id);
                    assert_eq!(together, separate);
                    let accepted: Vec<_> = together
                        .iter()
                        .filter_map(|&(c, r)| r.ok().map(|_| c))
                        .collect();
                    assert!(accepted.len() > 10);
                    for (i, &a) in accepted.iter().enumerate() {
                        for &b in &accepted[..i] {
                            let arc = a
                                .direction
                                .cross(*b.direction)
                                .length()
                                .atan2(a.direction.dot(*b.direction));
                            assert!(arc + 1e-7 >= radius(a) + radius(b));
                        }
                    }
                }
            }
        }
        assert_eq!(seams, 20);
    }

    #[test]
    fn camera_paths_reloads_and_density_preserve_slots() {
        let cells = Cell::covering(Dir3::Y, 0.035);
        let full = generate(17, 2, &cells, &LAYERS, place);
        let mut path = cells.clone();
        path.reverse();
        path.extend(&cells);
        assert_eq!(full, generate(17, 2, &path, &LAYERS, place));
        let mut shuffled = cells.clone();
        shuffled.sort_by_key(|c| mix(c.key() as u64));
        let mut jobs = std::thread::scope(|scope| {
            let handles: Vec<_> = shuffled
                .chunks(4)
                .map(|chunk| scope.spawn(move || generate(17, 2, chunk, &LAYERS, place)))
                .collect();
            handles
                .into_iter()
                .flat_map(|j| j.join().unwrap())
                .collect::<Vec<_>>()
        });
        jobs.sort_by_key(|(c, _)| c.id);
        assert_eq!(full, jobs);
        let thin = generate(17, 2, &cells, &LAYERS[..1], |c| {
            Ok::<_, ()>(Placement {
                density: 0.37,
                ..place(c).unwrap()
            })
        });
        assert!(thin.iter().any(|(_, r)| r.is_ok()));
        for entry in thin.iter().filter(|(_, r)| r.is_ok()) {
            assert!(full.contains(entry));
        }
        assert_ne!(full, generate(17, 3, &cells, &LAYERS, place));
        assert_ne!(full, generate(18, 2, &cells, &LAYERS, place));
    }

    #[test]
    fn area_correction_has_no_face_edge_or_pole_excess() {
        let mut counts = [0usize; 3];
        let mut areas = [0f64; 3];
        for face in 0..6 {
            for (i, (x, y)) in [(32, 32), (0, 32), (0, 0)].into_iter().enumerate() {
                let cell = Cell::new(face, x, y);
                assert_eq!(Cell::containing(cell.center()), cell);
                // Exact solid angle of a rectangle on the unit cube.
                let f = |x: u8, y: u8| {
                    let (a, b) = (tangent(x as f32) as f64, tangent(y as f32) as f64);
                    (a * b).atan2((1. + a * a + b * b).sqrt())
                };
                areas[i] += f(x + 1, y + 1) - f(x + 1, y) - f(x, y + 1) + f(x, y);
                for index in 0..8192 {
                    let id = Slot {
                        body: 0,
                        layer: 0,
                        cell,
                        index,
                    };
                    counts[i] += usize::from(id.sample(42).is_some());
                }
            }
        }
        for i in 1..3 {
            let ratio = counts[i] as f64 * areas[0] / (counts[0] as f64 * areas[i]);
            assert!((ratio - 1.).abs() < 0.02, "{counts:?}");
        }
    }
}
