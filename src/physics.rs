//! Optional Newtonian point-mass gravity in the game's own consistent units.
use crate::CelestialBody;
use bevy::prelude::*;

/// Linear velocity in game units per simulated second, relative to the shared frame.
#[derive(Component, Default, Debug, Clone, Copy)]
pub struct Velocity(pub Vec3);

/// Opt a root entity into gravity. Without Velocity it acts as a fixed source.
#[derive(Component)]
pub struct GravityMember;

/// Settings for the optional fixed-step Newtonian integrator.
#[derive(Resource, Clone, Copy)]
pub struct Gravity {
    /// Gravitational constant expressed in the game's mass, length and time units.
    pub constant: f32,
    /// Simulated seconds per game second. Set to zero to pause.
    pub time_scale: f32,
    /// Distance in game units used to soften close encounters.
    pub softening: f32,
}
impl Default for Gravity {
    fn default() -> Self {
        Self {
            constant: 1.0,
            time_scale: 1.0,
            softening: 0.001,
        }
    }
}
impl Gravity {
    /// Circular speed around one stationary point mass with the configured softening.
    pub fn circular_speed(&self, central_mass: f32, distance: f32) -> f32 {
        let r2 = distance * distance + self.softening * self.softening;
        distance * (self.constant * central_mass / r2.powf(1.5)).sqrt()
    }
}

/// Optional pairwise gravity for [`GravityMember`] roots in a single coordinate system.
pub struct GravityPlugin;
impl Plugin for GravityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gravity>()
            .add_systems(FixedUpdate, integrate);
    }
}

#[derive(Clone, Copy)]
struct Particle {
    p: Vec3,
    mass: f32,
    velocity: Option<Vec3>,
}

fn accelerations(bodies: &[Particle], g: &Gravity, output: &mut [Vec3]) {
    output.fill(Vec3::ZERO);
    for (i, a) in bodies.iter().enumerate() {
        for (j, b) in bodies.iter().enumerate().skip(i + 1) {
            let d = b.p - a.p;
            let r2 = (d.length_squared() + g.softening * g.softening).max(1e-12);
            let force = d * (g.constant / (r2 * r2.sqrt()));
            output[i] += force * b.mass;
            output[j] -= force * a.mass;
        }
    }
}

// Kick-drift-kick leapfrog. Reuse each final acceleration in the next substep.
fn simulate(bodies: &mut [Particle], g: &Gravity, seconds: f32) {
    let steps = (seconds.abs() * 120.0).ceil().clamp(1.0, 256.0) as usize;
    let dt = seconds / steps as f32;
    let mut a = vec![Vec3::ZERO; bodies.len()];
    accelerations(bodies, g, &mut a);
    for _ in 0..steps {
        for (b, &acc) in bodies.iter_mut().zip(&a) {
            if let Some(v) = &mut b.velocity {
                *v += acc * (0.5 * dt);
                b.p += *v * dt;
            }
        }
        accelerations(bodies, g, &mut a);
        for (b, &acc) in bodies.iter_mut().zip(&a) {
            if let Some(v) = &mut b.velocity {
                *v += acc * (0.5 * dt);
            }
        }
    }
}

fn integrate(
    time: Res<Time<Fixed>>,
    g: Res<Gravity>,
    mut objects: Query<
        (&CelestialBody, &mut Transform, Option<&mut Velocity>),
        With<GravityMember>,
    >,
) {
    if g.time_scale == 0.0 {
        return;
    }
    let mut states: Vec<_> = objects
        .iter()
        .map(|(body, t, v)| Particle {
            p: t.translation,
            mass: body.mass,
            velocity: v.map(|v| v.0),
        })
        .collect();
    simulate(&mut states, &g, time.delta_secs() * g.time_scale);
    for ((_, mut t, v), s) in objects.iter_mut().zip(states) {
        if let (Some(mut v), Some(speed)) = (v, s.velocity) {
            t.translation = s.p;
            v.0 = speed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_circular_orbit_and_fixed_primary() {
        let g = Gravity::default();
        let mut pair = [
            Particle {
                p: Vec3::ZERO,
                mass: 1.0,
                velocity: None,
            },
            Particle {
                p: Vec3::X,
                mass: 0.01,
                velocity: Some(Vec3::Z * g.circular_speed(1.0, 1.0)),
            },
        ];
        for _ in 0..1000 {
            simulate(&mut pair, &g, std::f32::consts::TAU / 100.0);
        }
        assert_eq!(pair[0].p, Vec3::ZERO);
        assert!(pair[1].p.distance(Vec3::X) < 0.005);
    }
    #[test]
    fn two_dynamic_bodies_conserve_momentum() {
        let mut pair = [
            Particle {
                p: Vec3::X,
                mass: 2.0,
                velocity: Some(Vec3::ZERO),
            },
            Particle {
                p: -Vec3::X,
                mass: 1.0,
                velocity: Some(Vec3::ZERO),
            },
        ];
        simulate(&mut pair, &Gravity::default(), 0.5);
        assert!(pair[0].p.x < 1.0);
        assert!((2.0 * pair[0].velocity.unwrap() + pair[1].velocity.unwrap()).length() < 1e-6);
    }
}
