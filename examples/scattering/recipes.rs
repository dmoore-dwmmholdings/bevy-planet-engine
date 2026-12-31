//! Example game policy. Nothing in the scatter engine names these objects.
use bevy::prelude::*;
use bevy_planet_engine::{prelude::*, scatter::*};

pub const TREE: u32 = 1;
pub const BOULDER: u32 = 2;
pub const BRUSH: u32 = 3;

const TREES: Layer = Layer {
    key: TREE,
    slots: 82,
    max_radius: 0.00125,
};
const ROCKS: Layer = Layer {
    key: BOULDER,
    slots: 32,
    max_radius: 0.001,
};
const SHRUBS: Layer = Layer {
    key: BRUSH,
    slots: 88,
    max_radius: 0.00072,
};

pub fn layers(body: Body) -> &'static [Layer] {
    match body {
        Body::Moon => &[ROCKS],
        Body::Planet => &[TREES, ROCKS, SHRUBS],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Veto {
    Water,
    Slope,
    Support,
    Habitat,
}

pub fn scale(c: Candidate) -> f32 {
    0.75 + 0.5 * c.size
}

// Conservative upright envelopes enclose the proxy meshes at any yaw.
// The squat models have buried lower halves and a narrow central support.
pub fn shape(c: Candidate) -> UprightFootprint {
    let (base, outer, height, sink, drop, slope) = match c.id.layer {
        TREE => (0.00014, 0.0008, 0.001, 0.0003, 0.0012, 30_f32),
        BOULDER => (0.00022, 0.0008, 0.0006, 0.00037, 0.0009, 45.),
        BRUSH => (0.00014, 0.00055, 0.00043, 0.00023, 0.00065, 38.),
        _ => unreachable!(),
    };
    let s = scale(c);
    UprightFootprint {
        base_radius: base * s,
        clearance_radius: outer * s,
        clearance_height: height * s,
        max_sink: sink * s,
        max_drop: drop * s,
        max_slope: slope.to_radians(),
        margin: 0.00001,
    }
}

pub fn evaluate(sampler: &SurfaceSampler, c: Candidate) -> Result<Placement, Veto> {
    let f = shape(c);
    let d = c.direction;
    let site = sampler.site(d);
    let blocker = c.id.layer != BRUSH;
    let buffer = if blocker {
        1.25 * f.clearance_radius
    } else {
        f.base_radius
    };
    if site.depth > 0. || sampler.overlaps_river(d, buffer) {
        return Err(Veto::Water);
    }
    let outer = sampler.probe(d, f.clearance_radius).ok_or(Veto::Support)?;
    let base = sampler.probe(d, f.base_radius).ok_or(Veto::Support)?;
    if outer.max_depth > 0. || base.max_depth > 0. {
        return Err(Veto::Water);
    }
    if base.slope.max(outer.slope) > f.max_slope {
        return Err(Veto::Slope);
    }
    if blocker {
        let rim = sampler.probe(d, buffer).ok_or(Veto::Support)?;
        if rim.max_depth > 0. {
            return Err(Veto::Water);
        }
        if rim.slope.max(outer.slope).max(base.slope) > 0.9 * f.max_slope {
            return Err(Veto::Slope);
        }
        if rim.roughness > 0.2 * f.clearance_radius {
            return Err(Veto::Support);
        }
    }
    let sink = base.drop + f.margin;
    if sink > f.max_sink
        || outer.rise + sink + f.margin > f.clearance_height
        || outer.drop > f.max_drop
        || outer.roughness > 0.35 * f.clearance_radius
    {
        return Err(Veto::Support);
    }
    // Continuous in body space across face boundaries. Combine broad stands
    // and finer breaks. Brush favours the margins of the same stands.
    let p = *d * 100.;
    let patch = (0.5
        + 0.32 * (p.x * 1.6 + p.y).sin()
        + 0.31 * (p.z * 2.3 - p.x).cos()
        + 0.13 * (p.y * 6. + p.z * 4.).sin())
    .clamp(0., 1.);
    let moisture = outer.moisture.unwrap_or_default().clamp(0., 1.);
    let falloff = (1. - (outer.slope / f.max_slope).powi(4)).clamp(0., 1.);
    let (radius, density) = match c.id.layer {
        TREE | BRUSH if moisture < 0.2 || d.y.abs() > 0.8 || site.elevation > 0.03 => {
            return Err(Veto::Habitat);
        }
        TREE => (0.001, patch * 1.6 * moisture),
        BRUSH => (0.00057, 0.13 + 0.64 * (1. - (2. * patch - 1.).abs())),
        BOULDER => (0.0008, 0.32 + 0.5 * outer.slope + 0.24 * (1. - moisture)),
        _ => unreachable!(),
    };
    Ok(Placement {
        radius: radius * scale(c),
        collision_radius: match c.id.layer {
            TREE => f.base_radius,
            BOULDER => 0.00068 * scale(c),
            _ => 0.,
        },
        density: (density * falloff).clamp(0., 1.),
    })
}

pub fn focus(sampler: &SurfaceSampler, body: Body) -> Dir3 {
    if body == Body::Moon {
        Dir3::Z
    } else {
        (0..4096)
            .find_map(|i| {
                let y = 1. - 2. * (i as f32 + 0.5) / 4096.;
                if y.abs() > 0.32 {
                    return None;
                }
                let (a, b) = (i as f32 * 2.3999631).sin_cos();
                let r = (1. - y * y).sqrt();
                let d = Dir3::new(Vec3::new(r * a, y, r * b)).ok()?;
                let p = sampler.probe(d, 0.0008)?;
                ((0.006..0.012).contains(&p.site.elevation)
                    && p.moisture? > 0.42
                    && p.max_depth == 0.
                    && (0.10..0.27).contains(&p.slope)
                    && p.rise < 0.0006
                    && p.drop < 0.0012)
                    .then_some(d)
            })
            .expect("dry hillside")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moon_yields_only_rocks_and_regenerates_after_eviction() {
        let world = Preset::Temperate.world(42);
        let load = || {
            let terrain = world.sampler(Body::Moon);
            generate(
                world.seed,
                10,
                &[Cell::containing(Dir3::Z)],
                layers(Body::Moon),
                |c| evaluate(&terrain, c),
            )
        };
        let first = load();
        assert_eq!(first, load());
        assert!(first.iter().all(|(c, _)| c.id.layer == BOULDER));
        assert!(first.iter().any(|(_, r)| r.is_ok()));
    }
}
