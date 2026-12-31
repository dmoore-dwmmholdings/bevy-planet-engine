//! View-dependent display of opaque, body-lit scatter meshes.
use crate::{TerrainLod, TerrainRefinement, material::Surface};
use bevy::{camera::visibility::VisibilitySystems, prelude::*, render::storage::ShaderBuffer};

/// Place standalone meshes and submit canopy coverage in this PostUpdate set.
/// Transform propagation has run, so also update each mesh's GlobalTransform.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PropPresentation;

/// Per-body palette of opaque solid colours. Attach to the celestial body and
/// share its handles across props. Meshes need positions, normals and UV0.
/// The planet plugin refreshes the light, atmosphere and body frame every frame.
#[derive(Component)]
pub struct PropPalette(Vec<(Handle<Surface>, Vec3)>);

impl PropPalette {
    /// Reserve a material for each colour in order. Alpha is ignored.
    pub fn new(materials: &Assets<Surface>, colors: impl IntoIterator<Item = Color>) -> Self {
        Self(
            colors
                .into_iter()
                .map(|color| {
                    let c = color.to_linear();
                    (
                        materials.reserve_handle(),
                        Vec3::new(c.red, c.green, c.blue),
                    )
                })
                .collect(),
        )
    }

    /// Shared handle at the given zero-based palette index.
    pub fn material(&self, index: usize) -> MeshMaterial3d<Surface> {
        MeshMaterial3d(self.0[index].0.clone())
    }
}

/// Smooth transition driven by projected diameter in physical pixels.
/// Separate enter and exit thresholds prevent repeated activation near the cutoff.
#[derive(Default, Clone, Copy, Debug)]
pub struct PropDetail {
    active: bool,
}

impl PropDetail {
    /// Returns a uniform display scale in `[0, 1]`. Use the same factor for part
    /// offsets, mesh scales and contact dimensions. Keep simulation size fixed.
    pub fn update(&mut self, diameter_px: f32, display_rank: f32) -> f32 {
        let cutoff = 4. + 3. * display_rank.clamp(0., 1.);
        if !diameter_px.is_finite() || diameter_px <= cutoff {
            self.active = false;
        } else if diameter_px >= cutoff + 0.5 {
            self.active = true;
        }
        if !self.active {
            return 0.;
        }
        let t = ((diameter_px - cutoff) / 6.).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }
}

const SIDE: usize = 256;

/// Local canopy coverage in a tangent square on one planet. Attach to the
/// body and call [`Self::begin`] before stamping this view's seated trees.
/// Outside the patch the shader retains all of its painted foliage.
#[derive(Component, Default)]
pub struct CanopyMask {
    axes: [Vec4; 2],
    weights: Vec<f32>,
    buffer: Option<Handle<ShaderBuffer>>,
    uploaded: Vec<f32>,
    active: bool,
}

impl CanopyMask {
    /// Clear coverage. The half-width is in nominal radii.
    pub fn begin(&mut self, center: Dir3, half_width: f32) {
        assert!(half_width.is_finite() && half_width > 0.);
        let (x, y) = center.any_orthonormal_pair();
        let scale = 0.5 / half_width;
        self.axes = [(x * scale).extend(SIDE as f32), (y * scale).extend(0.)];
        self.weights.resize(SIDE * SIDE, 0.);
        self.weights.fill(0.);
        self.active = false;
    }

    /// Suppress painted crown detail locally. Supply the full crown radius in
    /// nominal radii and the display scale returned by [`PropDetail::update`].
    pub fn stamp(&mut self, direction: Dir3, radius: f32, strength: f32) {
        let [x, y] = self.axes.map(|v| v.truncate());
        if x.cross(y).dot(*direction) <= 0. || radius <= 0. || strength <= 0. {
            return;
        }
        let center = (Vec2::new(x.dot(*direction), y.dot(*direction)) + 0.5) * SIDE as f32;
        let r = (radius * x.length() * SIDE as f32).max(1.);
        let bound = |v: Vec2| v.clamp(Vec2::ZERO, Vec2::splat(SIDE as f32)).as_uvec2();
        let lo = bound(center - 2. * r);
        let hi = bound((center + 2. * r).ceil());
        for row in lo.y..hi.y {
            for col in lo.x..hi.x {
                let d = (Vec2::new(col as f32, row as f32) + 0.5).distance(center) / r;
                let weight = (2. - d).clamp(0., 1.) * strength.clamp(0., 1.);
                let value = &mut self.weights[row as usize * SIDE + col as usize];
                *value = value.max(weight);
                self.active |= weight > 0.;
            }
        }
    }
}

pub(crate) fn register(app: &mut App) {
    app.configure_sets(
        PostUpdate,
        PropPresentation
            .after(TerrainRefinement)
            .before(VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(
        PostUpdate,
        sync.after(PropPresentation)
            .after(crate::plugin::illuminate),
    );
}

fn sync(
    terrain: Query<(&ChildOf, &MeshMaterial3d<Surface>), With<TerrainLod>>,
    mut palettes: Query<(
        Option<&PropPalette>,
        Option<&mut CanopyMask>,
        Option<&mut crate::Deformation>,
    )>,
    mut materials: ResMut<Assets<Surface>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) {
    for (parent, handle) in &terrain {
        let Ok((palette, mut mask, marks)) = palettes.get_mut(parent.parent()) else {
            continue;
        };
        if palette.is_none() && mask.is_none() && marks.is_none() {
            continue;
        }
        let Some(mut ground) = materials.get_mut(&handle.0) else {
            continue;
        };
        let active = mask.as_deref_mut().filter(|m| m.active);
        let weights = active.as_ref().map_or(&[][..], |m| m.weights.as_slice());
        let changed = active.as_ref().is_some_and(|m| m.weights != m.uploaded);
        if let Some((buffer, start)) = marks.and_then(|mut layer| {
            layer
                .bypass_change_detection()
                .upload(&mut buffers, weights, changed)
        }) {
            ground.rivers = buffer;
            ground.climate.set_deformation(start);
            if let Some(mask) = active {
                ground.climate.set_canopy(mask.axes);
                // A standalone mask upload will be needed when damage is removed.
                if changed {
                    mask.uploaded.clone_from(&mask.weights);
                    mask.buffer = None;
                }
            }
        } else if let Some(mask) = active {
            if changed || mask.buffer.is_none() {
                let data = ShaderBuffer::from(mask.weights.clone());
                if let Some(h) = &mask.buffer {
                    buffers.insert(h.id(), data).unwrap();
                } else {
                    mask.buffer = Some(buffers.add(data));
                }
                mask.uploaded.clone_from(&mask.weights);
            }
            ground.rivers = mask.buffer.clone().unwrap();
            ground.climate.set_canopy(mask.axes);
        }
        if let Some(palette) = palette {
            let source = ground.clone();
            drop(ground);
            for (h, color) in &palette.0 {
                let mut prop = source.clone();
                prop.climate.set_prop(*color);
                prop.planet = None;
                materials.insert(h.id(), prop).unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transition_is_ranked_and_hysteretic() {
        let mut detail = PropDetail::default();
        assert_eq!(detail.update(4.3, 0.), 0.);
        assert_eq!(detail.update(7., 0.), 0.5);
        assert!(detail.update(4.3, 0.) > 0.);
        assert_eq!(detail.update(4., 0.), 0.);
        assert_eq!(detail.update(7., 1.), 0.);
        assert_eq!(detail.update(13., 1.), 1.);
    }
    #[test]
    fn canopy_is_local_and_resets() {
        let mut mask = CanopyMask::default();
        mask.begin(Dir3::Y, 0.05);
        mask.stamp(Dir3::NEG_Y, 0.001, 1.);
        assert!(!mask.active);
        mask.stamp(Dir3::Y, 0.001, 0.75);
        mask.stamp(Dir3::Y, 0.001, 0.25);
        assert_eq!(mask.weights[SIDE * (SIDE / 2) + SIDE / 2], 0.75);
        assert_eq!(mask.weights[0], 0.);
        mask.begin(Dir3::Y, 0.05);
        assert!(mask.weights.iter().all(|&w| w == 0.));
        assert!(!mask.active);
    }
}
