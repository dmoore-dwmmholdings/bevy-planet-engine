//! Unwrapped, Y-up terrain in game units. XZ is the horizontal plane.
use crate::{
    Terrain, World,
    noise::{fbm, noise, unit},
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

/// Infinite XZ grid with deterministic heights, triangle normals and chunk meshes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatTerrain {
    /// Generation settings shared by all chunks.
    pub world: World,
    spacing: f32,
}

/// Terrain and climate at a point on the triangulated grid.
#[derive(Clone, Copy, Debug)]
pub struct FlatSample {
    /// Y coordinate of the triangle, including the submerged bed.
    pub height: f32,
    /// Face normal for gameplay. The renderer smooths vertex normals.
    pub normal: Vec3,
    /// Interpolated moisture at the sample location.
    pub moisture: f32,
}
impl FlatSample {
    /// Depth below the mean water plane in game units, zero on land.
    pub fn depth(self) -> f32 {
        (-self.height).max(0.)
    }
}

/// World-space mesh data ready for a triangle collider. No translation is required.
pub struct FlatChunk {
    /// Positions in world units, including the submerged bed.
    pub vertices: Vec<[f32; 3]>,
    /// Index triples into [`Self::vertices`].
    pub triangles: Vec<[u32; 3]>,
    normals: Vec<[f32; 3]>,
    climate: Vec<[f32; 2]>,
}
impl FlatChunk {
    fn mesh(&self, water: bool) -> Mesh {
        let mut pos = self.vertices.clone();
        if water {
            for p in &mut pos {
                p[1] = 0.;
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_indices(Indices::U32(self.triangles.clone().into_flattened()))
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals.clone())
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            if water {
                self.climate.clone()
            } else {
                self.climate.iter().map(|c| [1., c[1]]).collect::<Vec<_>>()
            },
        )
    }
    /// Build the ground mesh with smooth shading and climate attributes.
    pub fn terrain_mesh(&self) -> Mesh {
        self.mesh(false)
    }
    /// Return a sea-level mesh only if part of the chunk lies underwater.
    pub fn water_mesh(&self) -> Option<Mesh> {
        self.vertices
            .iter()
            .any(|p| p[1] < 0.)
            .then(|| self.mesh(true))
    }
}

impl FlatTerrain {
    /// Number of grid cells along each edge of a chunk.
    pub const CELLS: i32 = 64;
    /// Create a grid with three game units between adjacent vertices.
    pub fn new(world: World) -> Self {
        Self { world, spacing: 3. }
    }
    /// Set the grid pitch in game units. Panics if the value is nonpositive or nonfinite.
    pub fn with_spacing(mut self, units: f32) -> Self {
        assert!(units.is_finite() && units > 0.);
        self.spacing = units;
        self
    }
    /// Horizontal distance between adjacent vertices.
    pub fn spacing(&self) -> f32 {
        self.spacing
    }
    /// Chunk side length in game units.
    pub fn chunk_width(&self) -> f32 {
        self.spacing * Self::CELLS as f32
    }
    /// Chunk containing a position, using floor division across the origin.
    pub fn chunk_at(&self, xz: Vec2) -> IVec2 {
        (xz / self.chunk_width()).floor().as_ivec2()
    }

    // Evaluate only at integer grid sites so neighbors share exact vertices.
    fn vertex(&self, cell: IVec2) -> Vec2 {
        let w = self.world;
        let p = w.profile;
        let seed = w.seed;
        let pos = cell.as_vec2() * self.spacing;
        let v = (pos * (p.frequency.clamp(0.35, 3.5) / 510.)).extend(3.7 + unit(seed) * 19.);
        let warp = Vec3::new(fbm(v * 1.65, seed ^ 41, 3), fbm(v * 1.65, seed ^ 55, 3), 0.);
        let q = v + warp * 0.20;
        let land = fbm(q, seed ^ 162, 5);
        let ridge = 1. - fbm(q * 2.18, seed ^ 48, 4).abs().min(1.);
        let mountains = (0.26 + 0.74 * ridge.powi(2)) * (land * 1.55 + 0.07).clamp(0., 1.);
        let low = land * 93.;
        let h = match p.terrain {
            Terrain::Continents => low * 0.78 + mountains * 78.,
            Terrain::Dunes => {
                let phase = q.x * 45. + q.y * 12. + warp.y * 5.;
                low * 0.44 + 16. * (0.5 + 0.5 * phase.sin()).powi(2) + mountains * 26.
            }
            Terrain::Glaciers => {
                low * 0.7 + mountains * 135. + 16. * (land * 5.).tanh()
                    - 8. * (1. - noise(q * 8., seed ^ 7).abs().min(1.)).powi(8)
            }
            Terrain::Calderas => {
                let d = (q.truncate() * 1.72).fract_gl().distance(Vec2::splat(0.5));
                let rim = (1. - ((d - 0.135) * 3.5).abs()).max(0.);
                low * 0.55 + 115. * rim.powi(2) - 57. * (1. - d * 6.).max(0.) - 24.
            }
            Terrain::Spires => low * 0.94 + mountains * 53. + ridge.powi(7) * 48. - 14.,
            Terrain::Islands => low * 0.67 + 29. * fbm(q * 3.7, seed ^ 193, 4) + mountains * 52.,
        };
        let grit = fbm(v * 18., seed ^ 918, 3) * p.roughness.clamp(0., 2.);
        let y = (h + grit * 2.2) * p.relief.clamp(0.1, 2.) - w.sea_level * 3400.;
        Vec2::new(y, 0.5 + 0.63 * fbm(v * 1.21, seed ^ 9047, 4))
    }

    /// Barycentric interpolation on the same diagonal used by chunk().
    pub fn sample(&self, xz: Vec2) -> FlatSample {
        let uv = xz / self.spacing;
        let i = uv.floor().as_ivec2();
        let f = uv - uv.floor();
        let (origin, step, t) = if f.x + f.y <= 1. {
            (i, 1, f)
        } else {
            (i + IVec2::ONE, -1, Vec2::ONE - f)
        };
        let a = self.vertex(origin);
        let dx = self.vertex(origin + IVec2::X * step) - a;
        let dz = self.vertex(origin + IVec2::Y * step) - a;
        let uv = a + t.x * dx + t.y * dz;
        let sign = step as f32;
        FlatSample {
            height: uv.x,
            normal: Vec3::new(-sign * dx.x, self.spacing, -sign * dz.x).normalize(),
            moisture: (uv.y + self.world.profile.moisture).clamp(0., 1.),
        }
    }

    /// Generate one chunk at integer grid coordinates, including shared edges.
    pub fn chunk(&self, index: IVec2) -> FlatChunk {
        let n = Self::CELLS;
        let start = index * n;
        // A one-vertex apron supplies central differences even at tile edges.
        let mut values = Vec::with_capacity(((n + 3) * (n + 3)) as usize);
        for z in -1..=n + 1 {
            for x in -1..=n + 1 {
                values.push(self.vertex(start + IVec2::new(x, z)));
            }
        }
        let at = |x, z| values[((z + 1) * (n + 3) + x + 1) as usize];
        let size = ((n + 1) * (n + 1)) as usize;
        let mut vertices = Vec::with_capacity(size);
        let mut normals = Vec::with_capacity(size);
        let mut climate = Vec::with_capacity(size);
        let mut triangles = Vec::with_capacity((2 * n * n) as usize);
        for z in 0..=n {
            for x in 0..=n {
                let p = (start + IVec2::new(x, z)).as_vec2() * self.spacing;
                let v = at(x, z);
                let normal = Vec3::new(
                    at(x - 1, z).x - at(x + 1, z).x,
                    2. * self.spacing,
                    at(x, z - 1).x - at(x, z + 1).x,
                )
                .normalize();
                vertices.push([p.x, v.x, p.y]);
                normals.push(normal.to_array());
                climate.push(v.to_array());
                if x < n && z < n {
                    let a = (z * (n + 1) + x) as u32;
                    let b = a + (n + 1) as u32;
                    triangles.extend([[a, b, a + 1], [a + 1, b, b + 1]]);
                }
            }
        }
        FlatChunk {
            vertices,
            triangles,
            normals,
            climate,
        }
    }
}

// Decorative trees are a separate mesh. The collider and the surface query
// continue to describe the bare ground beneath the forest.
impl FlatTerrain {
    pub(crate) fn forest(&self, chunk: &FlatChunk, ground: &mut Mesh) -> Option<Mesh> {
        use crate::Preset;
        let p = self.world.profile;
        if !matches!(p.palette, Preset::Temperate | Preset::Frozen) {
            return None;
        }
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            ground.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        else {
            return None;
        };
        let mut vertices = Vec::new();
        let mut normals = Vec::new();
        let mut data = Vec::new();
        let mut indices = Vec::new();
        let n = Self::CELLS as usize;
        for z in 0..n {
            for x in 0..n {
                let i = z * (n + 1) + x;
                let origin = Vec3::from(chunk.vertices[i]);
                if origin.y < 4. || origin.y > 83. || chunk.normals[i][1] < 0.81 {
                    continue;
                }
                let key = self.world.seed ^ origin.x.to_bits().rotate_left(17) ^ origin.z.to_bits();
                let wet = chunk.climate[i][1] + p.moisture;
                let cover = (wet - 0.26).clamp(0., 0.73) * 0.32 * (self.spacing / 3.).powi(2);
                if unit(key) > cover {
                    continue;
                }
                let uv = Vec2::new(unit(key ^ 51), unit(key ^ 52));
                let foot = origin.xz() + uv * self.spacing;
                let base = Vec3::new(foot.x, self.sample(foot).height - 0.42, foot.y);
                if base.y < 2. {
                    continue;
                }
                let height = 5. + unit(key ^ 42) * 10.;
                // Approximate canopy occlusion on the ground. Keep boundary
                // samples unchanged so neighboring meshes always match.
                for row in z.saturating_sub(1).max(1)..=(z + 2).min(n - 1) {
                    for col in x.saturating_sub(1).max(1)..=(x + 2).min(n - 1) {
                        let slot = row * (n + 1) + col;
                        let dist = Vec3::from(chunk.vertices[slot]).xz().distance(foot);
                        let shade = (1. - dist / (0.4 * height)).clamp(0., 1.);
                        uvs[slot][0] = uvs[slot][0].min(1. - 0.78 * shade);
                    }
                }
                let angle = unit(key ^ 118) * std::f32::consts::TAU;
                for tier in 0..6 {
                    let trunk = tier == 0;
                    let start = if trunk {
                        0.
                    } else {
                        0.08 + tier as f32 * 0.125
                    };
                    let size = if trunk {
                        0.87
                    } else {
                        0.44 - tier as f32 * 0.029
                    };
                    let width = if trunk {
                        0.022
                    } else {
                        0.215 - tier as f32 * 0.023
                    };
                    let first = vertices.len() as u32;
                    let sides = 7u32;
                    let top = base + Vec3::Y * (height * (start + size));
                    vertices.push(top.to_array());
                    normals.push(Vec3::Y.to_array());
                    data.push([1., if trunk { -1. } else { unit(key ^ 25) }]);
                    for j in 0..sides {
                        let a = angle
                            + tier as f32 * 0.76
                            + std::f32::consts::TAU * j as f32 / sides as f32;
                        let dir = Vec3::new(a.cos(), 0., a.sin());
                        let jitter = unit(key ^ (tier * 97 + j));
                        let radius = width * (0.70 + 0.63 * jitter);
                        let y = start + if trunk { 0. } else { (jitter - 0.5) * 0.096 };
                        vertices.push((base + height * (dir * radius + Vec3::Y * y)).to_array());
                        normals.push((dir + Vec3::Y * 0.37).normalize().to_array());
                        data.push([0., if trunk { -1. } else { unit(key ^ 25) }]);
                        indices.extend([first, first + 1 + (j + 1) % sides, first + 1 + j]);
                    }
                }
            }
        }
        if vertices.is_empty() {
            return None;
        }
        Some(
            Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::RENDER_WORLD,
            )
            .with_inserted_indices(Indices::U32(indices))
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, data),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Preset;
    #[test]
    fn adjacent_chunks_share_normals_and_both_triangles_match_queries() {
        let terrain = FlatTerrain::new(World::default());
        let a = terrain.chunk(IVec2::NEG_X);
        let b = terrain.chunk(IVec2::ZERO);
        let row = FlatTerrain::CELLS as usize + 1;
        for i in 0..row {
            let last = i * row + row - 1;
            assert_eq!(a.vertices[last], b.vertices[i * row]);
            assert_eq!(a.normals[last], b.normals[i * row]);
        }
        assert_eq!(terrain.chunk_at(Vec2::new(-0.1, 0.)), IVec2::NEG_X);
        for tri in a.triangles.iter().step_by(131) {
            let [v, w, u] = tri.map(|i| Vec3::from(a.vertices[i as usize]));
            let center = (v + w + u) / 3.;
            let s = terrain.sample(center.xz());
            assert!((s.height - center.y).abs() < 0.0001);
            assert!(s.normal.dot((w - v).cross(u - v).normalize()) > 0.9999);
        }
    }
    #[test]
    fn presets_and_water_are_deterministic() {
        for p in Preset::ALL {
            let mut t = FlatTerrain::new(p.world(u32::MAX)).with_spacing(1.);
            let at = Vec2::new(37.7, -45.6);
            let h = t.sample(at).height;
            assert_eq!(h, t.sample(at).height);
            t.world.sea_level += 0.01;
            assert!((t.sample(at).height - h + 34.).abs() < 0.0001);
        }
    }
}
