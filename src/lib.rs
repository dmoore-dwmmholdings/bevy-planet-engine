//! Deterministic spherical terrain for Bevy.
mod noise;
mod terrain;

pub use terrain::{Body, World};

/// Seamless 512px detail map. RG encodes local slope and B stores rock tone.
pub fn detail_tile() -> Vec<u8> {
    use bevy::prelude::*;
    const N: usize = 512;
    let mut heights = vec![0.0; N * N];
    for (i, h) in heights.iter_mut().enumerate() {
        let uv = Vec2::new((i % N) as f32, (i / N) as f32) / N as f32;
        let t = uv * uv * (3.0 - 2.0 * uv);
        let value = |a: Vec2| noise::fbm(((uv - a) * 12.0).extend(4.8), 478, 6);
        *h = value(Vec2::ZERO)
            .lerp(value(Vec2::X), t.x)
            .lerp(value(Vec2::Y).lerp(value(Vec2::ONE), t.x), t.y);
    }
    let at = |x: usize, y: usize| heights[(y % N) * N + x % N];
    let byte = |v: f32| ((v * 0.5 + 0.5) * 255.0) as u8;
    let mut bytes = Vec::with_capacity(4 * N * N);
    for y in 0..N {
        for x in 0..N {
            bytes.extend_from_slice(&[
                byte(4.0 * (at(x + N - 1, y) - at(x + 1, y))),
                byte(4.0 * (at(x, y + N - 1) - at(x, y + 1))),
                byte(at(x, y)),
                255,
            ]);
        }
    }
    bytes
}
