//! Opt-in local cache for generated geometry and the immutable drainage graph.
use crate::{
    Body, Branch, Lake, RiverNetwork, SurfaceSampler, World,
    channels::{self, Channels, STEPS, Segment},
};
use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
};
use std::io::{self, ErrorKind, Read, Write};

// Change the version whenever generation or the packed layout changes.
const MAGIC: &[u8; 8] = b"BPEPLN05";
fn key(w: &World, sub: u16) -> [u32; 10] {
    let p = &w.profile;
    [
        w.seed,
        w.sea_level.to_bits(),
        p.terrain as u32,
        p.frequency.to_bits(),
        p.relief.to_bits(),
        p.roughness.to_bits(),
        p.moisture.to_bits(),
        p.water.runoff.to_bits(),
        p.physics.radius().to_bits(),
        sub as u32,
    ]
}
fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "incompatible or damaged planet cache",
    )
}
fn checksum(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325, |v, &x| {
        (v ^ x as u64).wrapping_mul(0x100000001b3)
    })
}

/// Precomputed planet. Spawn alongside a matching CelestialBody to let
/// PlanetPlugin consume the base mesh once, or use into_parts directly.
/// Keep the sampler alive to share the indexed bake across systems.
#[derive(Component)]
pub struct PlanetBake {
    sampler: SurfaceSampler,
    subdivisions: u16,
    mesh: Option<Mesh>,
}
impl PlanetBake {
    /// Terrain and hydrology queries, also available after upload.
    pub fn sampler(&self) -> &SurfaceSampler {
        &self.sampler
    }
    /// Consume an unuploaded bake in a custom renderer.
    pub fn into_parts(self) -> (SurfaceSampler, Option<Mesh>) {
        (self.sampler, self.mesh)
    }
    pub(crate) fn take_mesh(&mut self, world: &World, sub: u16) -> Option<Mesh> {
        if self.subdivisions != sub || !self.sampler.world.same_surface(world) {
            return None;
        }
        self.mesh.take()
    }

    /// Save before spawning. Write to a fresh file or an empty byte buffer.
    pub fn write_to(&self, mut out: impl Write) -> io::Result<()> {
        let m = self.mesh.as_ref().ok_or_else(invalid)?;
        let attr = |a| {
            m.attribute(a)
                .and_then(|v| v.as_float3())
                .ok_or_else(invalid)
        };
        let Some(VertexAttributeValues::Float32x2(uv)) = m.attribute(Mesh::ATTRIBUTE_UV_0) else {
            return Err(invalid());
        };
        let Some(Indices::U32(idx)) = m.indices() else {
            return Err(invalid());
        };
        let hydro = self
            .sampler
            .channels
            .as_ref()
            .and_then(|b| b.get())
            .map(|c| (&c.network, &c.lakes, &c.branches, &c.segments));
        let bytes = rmp_serde::to_vec(&(
            attr(Mesh::ATTRIBUTE_POSITION)?,
            attr(Mesh::ATTRIBUTE_NORMAL)?,
            uv,
            idx,
            hydro,
        ))
        .map_err(io::Error::other)?;
        out.write_all(MAGIC)?;
        for v in key(&self.sampler.world, self.subdivisions) {
            out.write_all(&v.to_le_bytes())?;
        }
        out.write_all(&checksum(&bytes).to_le_bytes())?;
        out.write_all(&bytes)
    }
}
type Hydro = (RiverNetwork, Vec<Lake>, Vec<Branch>, Vec<Segment>);
type Packed = (
    Vec<[f32; 3]>,
    Vec<[f32; 3]>,
    Vec<[f32; 2]>,
    Vec<u32>,
    Option<Hydro>,
);
impl World {
    /// Filename for a trusted local cache directory. Includes the recipe,
    /// base resolution and format version. The reader verifies the full key.
    pub fn planet_cache_name(&self, subdivisions: u16) -> String {
        let bytes = key(self, subdivisions).map(u32::to_le_bytes);
        format!(
            "{}-{:016x}.bpe",
            std::str::from_utf8(MAGIC).unwrap(),
            checksum(bytes.as_flattened())
        )
    }

    /// Generate the immutable data needed to save or spawn this planet.
    pub fn bake_planet(&self, subdivisions: u16) -> PlanetBake {
        let sampler = self.sampler(Body::Planet);
        let mesh = Some(sampler.mesh(subdivisions));
        PlanetBake {
            sampler,
            mesh,
            subdivisions,
        }
    }
    /// Read a trusted local cache for this exact surface and base resolution.
    /// Treat errors as cache misses. Cosmetic palette changes are allowed.
    pub fn read_planet(&self, subdivisions: u16, mut input: impl Read) -> io::Result<PlanetBake> {
        let mut magic = [0; 8];
        input.read_exact(&mut magic)?;
        if &magic != MAGIC {
            return Err(invalid());
        }
        for v in key(self, subdivisions) {
            let mut b = [0; 4];
            input.read_exact(&mut b)?;
            if u32::from_le_bytes(b) != v {
                return Err(invalid());
            }
        }
        let mut check = [0; 8];
        input.read_exact(&mut check)?;
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        if checksum(&bytes) != u64::from_le_bytes(check) {
            return Err(invalid());
        }
        let (positions, normals, uv, indices, hydro): Packed =
            rmp_serde::from_slice(&bytes).map_err(|_| invalid())?;
        let n = 10 * (subdivisions as usize + 1).pow(2) + 2;
        if positions.len() != n
            || normals.len() != n
            || uv.len() != n
            || indices.len() != (n - 2) * 6
            || indices.iter().any(|&i| i as usize >= n)
            || hydro.is_some() != (self.profile.water.runoff > 0.)
        {
            return Err(invalid());
        }
        let mut sampler = self.raw_sampler(Body::Planet);
        if let Some((net, lakes, branches, segments)) = hydro {
            let count = net.reaches().len();
            if segments.len() != count * STEPS + branches.len() * crate::branches::BRANCH_STEPS
                || branches.iter().any(|b| b.reach >= count)
                || lakes.iter().enumerate().any(|(i, l)| {
                    l.shoreline().len() != crate::lakes::SPOKES
                        || l.spillway >= count
                        || l.downstream.is_some_and(|j| j >= i)
                })
                || net
                    .reaches()
                    .iter()
                    .enumerate()
                    .any(|(i, r)| r.downstream.is_some_and(|j| j >= i))
            {
                return Err(invalid());
            }
            sampler.channels = Some(channels::shared_with(*self, || {
                Channels::index(net, lakes, branches, segments)
            }));
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_indices(Indices::U32(indices))
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        Ok(PlanetBake {
            sampler,
            subdivisions,
            mesh: Some(mesh),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_rejects_stale_and_damaged_data() {
        let world = World::default();
        let original = world.bake_planet(18);
        let mut bytes = Vec::new();
        original.write_to(&mut bytes).unwrap();
        let mut changed = world;
        changed.profile.sky = 0;
        let mut restored = changed.read_planet(18, bytes.as_slice()).unwrap();
        let p = original.sampler().lakes()[0].center;
        assert_eq!(original.sampler().site(p), restored.sampler().site(p));
        assert!(restored.take_mesh(&world, 19).is_none());
        assert!(restored.take_mesh(&world, 18).is_some());
        assert!(restored.take_mesh(&world, 18).is_none());
        changed.seed += 1;
        assert!(changed.read_planet(18, bytes.as_slice()).is_err());
        assert!(world.read_planet(17, bytes.as_slice()).is_err());
        bytes[58] ^= 1;
        assert!(world.read_planet(18, bytes.as_slice()).is_err());
    }
}
