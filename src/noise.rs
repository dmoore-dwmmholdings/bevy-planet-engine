//! Stateless gradient noise. All layers are evaluated in 3D, including at the poles.
use bevy::prelude::*;

pub fn mix(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846ca68b);
    x ^ (x >> 16)
}

pub fn unit(seed: u32) -> f32 {
    (mix(seed) >> 8) as f32 / 16777216.0
}

fn gradient(cell: IVec3, d: Vec3, seed: u32) -> f32 {
    let h = mix(seed
        ^ (cell.x as u32).wrapping_mul(0x9e3779b1)
        ^ (cell.y as u32).wrapping_mul(0x85ebca77)
        ^ (cell.z as u32).wrapping_mul(0xc2b2ae3d));
    let g = match (h >> 2) % 3 {
        0 => d.xy(),
        1 => d.yz(),
        _ => d.zx(),
    };
    (if h & 1 == 0 { g.x } else { -g.x }) + if h & 2 == 0 { g.y } else { -g.y }
}

pub fn noise(p: Vec3, seed: u32) -> f32 {
    lattice(p, seed, None)
}

pub fn periodic(p: Vec3, seed: u32, period: i32) -> f32 {
    lattice(p, seed, Some(period))
}

fn lattice(p: Vec3, seed: u32, period: Option<i32>) -> f32 {
    let corner = p.floor();
    let d = p - corner;
    let t = d * d * d * (d * (d * 6.0 - 15.0) + 10.0);
    let edge = |y, z| {
        let eval = |x| {
            let offset = IVec3::new(x, y, z);
            let mut cell = corner.as_ivec3() + offset;
            if let Some(n) = period {
                cell = cell.rem_euclid(IVec3::splat(n));
            }
            gradient(cell, d - offset.as_vec3(), seed)
        };
        eval(0).lerp(eval(1), t.x)
    };
    let plane = |z| edge(0, z).lerp(edge(1, z), t.y);
    plane(0).lerp(plane(1), t.z)
}

pub fn fbm(mut p: Vec3, seed: u32, layers: u32) -> f32 {
    let mut value = 0.0;
    let mut weight = 1.0;
    for i in 0..layers {
        value += weight * noise(p, seed.wrapping_add(i));
        p = p.yzx() * 2.07 + Vec3::new(7.1, 2.7, 9.8);
        weight *= 0.51;
    }
    value
}
