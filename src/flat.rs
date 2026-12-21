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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlatTerrain {
    pub world: World,
    spacing: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FlatSample {
    /// Y coordinate of the triangle, including the submerged bed.
    pub height: f32,
    /// Face normal for gameplay. The renderer smooths vertex normals.
    pub normal: Vec3,
    pub moisture: f32,
}
impl FlatSample {
    pub fn depth(self) -> f32 {
        (-self.height).max(0.)
    }
}

/// World-space mesh data ready for a triangle collider. No translation is required.
pub struct FlatChunk {
    pub vertices: Vec<[f32; 3]>,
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
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.climate.clone())
    }
    pub fn terrain_mesh(&self) -> Mesh {
        self.mesh(false)
    }
    pub fn water_mesh(&self) -> Option<Mesh> {
        self.vertices
            .iter()
            .any(|p| p[1] < 0.)
            .then(|| self.mesh(true))
    }
}

impl FlatTerrain {
    pub const CELLS: i32 = 64;
    pub fn new(world: World) -> Self {
        Self { world, spacing: 3. }
    }
    pub fn with_spacing(mut self, units: f32) -> Self {
        assert!(units.is_finite() && units > 0.);
        self.spacing = units;
        self
    }
    pub fn spacing(&self) -> f32 {
        self.spacing
    }
    pub fn chunk_width(&self) -> f32 {
        self.spacing * Self::CELLS as f32
    }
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
        let mountains = ridge.powi(3) * (land * 2.2 + 0.16).clamp(0., 1.);
        let low = land * 93.;
        let h = match p.terrain {
            Terrain::Continents => low + mountains * 119.,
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
            Terrain::Spires => low * 0.94 + mountains * 53. + ridge.powi(9) * 69. - 14.,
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
