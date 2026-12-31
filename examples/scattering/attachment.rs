use super::*;
/// Fix the tilt before any camera-dependent LOD changes.
pub fn orientation(sampler: &SurfaceSampler, c: Candidate) -> Quat {
    let up = *c.direction;
    let blend = match c.id.layer {
        BOULDER => 0.75,
        BRUSH => 0.3,
        _ => 0.,
    };
    let axis = if blend > 0. {
        let n = sampler
            .probe(c.direction, shape(c).clearance_radius)
            .unwrap()
            .normal;
        up.lerp(n, blend).normalize()
    } else {
        up
    };
    Quat::from_axis_angle(axis, c.yaw) * Quat::from_rotation_arc(Vec3::Y, axis)
}

pub fn seat_low_model(
    ground: &GroundIndex,
    c: Candidate,
    eye: Vec3,
    rotation: Quat,
    f: UprightFootprint,
) -> Result<GroundSeat, ContactError> {
    let depth = if c.id.layer == BOULDER { 0.675 } else { 0.75 };
    let patches = [
        ContactPatch {
            center: Vec2::ZERO,
            half_size: Vec2::splat(f.base_radius),
            support: true,
            clearance: f.clearance_height,
        },
        ContactPatch {
            center: Vec2::ZERO,
            half_size: Vec2::new(1., depth) * f.clearance_radius,
            support: false,
            clearance: f.clearance_height,
        },
    ];
    ground.seat_oriented(
        c.direction,
        eye,
        OrientedFootprint {
            rotation,
            patches: &patches,
            max_sink: f.max_sink,
            max_drop: f.max_drop,
            max_slope: f.max_slope,
            margin: f.margin,
        },
    )
}
