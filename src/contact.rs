//! Ground contact for upright props. All lengths are fractions of body radius.
use crate::{Body, SurfaceSampler, SurfaceSite, lod::CapBounds};
use bevy::{
    mesh::{Indices, VertexAttributeValues},
    prelude::*,
};
use std::sync::Arc;

/// Camera-independent measurements in the tangent frame of a site.
/// Ring samples are a suitability filter. Use [`GroundIndex::seat`] for display.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceProbe {
    /// Bed and water at the centre.
    pub site: SurfaceSite,
    /// Outward normal of a least-squares plane over the footprint.
    pub normal: Vec3,
    /// Angle from radial up, in radians.
    pub slope: f32,
    /// Largest sampled rise above the centre.
    pub rise: f32,
    /// Largest sampled drop below the centre.
    pub drop: f32,
    /// Maximum perpendicular residual from the fitted plane.
    pub roughness: f32,
    /// Greatest sampled water depth, including the centre.
    pub max_depth: f32,
    /// Raw climate noise before latitude and material adjustments. Absent on moons.
    pub moisture: Option<f32>,
}

impl SurfaceSampler {
    /// Sample the bed at the centre and eight points on each of two rings.
    /// Returns None for a nonpositive or nonfinite footprint radius.
    pub fn probe(&self, direction: Dir3, radius: f32) -> Option<SurfaceProbe> {
        self.probe_with(direction, radius, |d| self.site(d))
    }

    pub(crate) fn probe_with(
        &self,
        direction: Dir3,
        radius: f32,
        sample: impl Fn(Dir3) -> SurfaceSite,
    ) -> Option<SurfaceProbe> {
        if !radius.is_finite() || radius <= 0. {
            return None;
        }
        let site = sample(direction);
        let up = *direction;
        let (x, y) = up.any_orthonormal_pair();
        let center = up * (1. + site.elevation);
        let mut max_depth = site.depth;
        let mut points = [Vec3::ZERO; 17];
        for (i, p) in points[1..].iter_mut().enumerate() {
            let angle = (i % 8) as f32 * std::f32::consts::FRAC_PI_4;
            let r = if i < 8 { radius * 0.5 } else { radius };
            let d = Dir3::new(center + (x * angle.cos() + y * angle.sin()) * r).ok()?;
            let s = sample(d);
            max_depth = max_depth.max(s.depth);
            let delta = *d * (1. + s.elevation) - center;
            *p = Vec3::new(delta.dot(x), delta.dot(y), delta.dot(up));
        }
        let mean = points.iter().sum::<Vec3>() / points.len() as f32;
        let mut cov = Mat3::ZERO;
        let mut rise = 0_f32;
        let mut drop = 0_f32;
        for p in points {
            let v = p - mean;
            cov += Mat3::from_cols(v * v.x, v * v.y, v * v.z);
            rise = rise.max(p.z);
            drop = drop.max(-p.z);
        }
        let xy = Mat2::from_cols(cov.x_axis.truncate(), cov.y_axis.truncate());
        if xy.determinant() <= 0. {
            return None;
        }
        let gradient = xy.inverse() * cov.z_axis.truncate();
        let n = (-gradient).extend(1.).try_normalize()?;
        Some(SurfaceProbe {
            site,
            normal: x * n.x + y * n.y + up * n.z,
            slope: n.z.acos(),
            rise,
            drop,
            max_depth,
            roughness: points
                .iter()
                .map(|p| (*p - mean).dot(n).abs())
                .fold(0., f32::max),
            moisture: self.moisture(direction),
        })
    }
}

/// Radially upright model envelope, already scaled. The pivot is at the base.
/// Radii enclose the model regardless of its yaw.
#[derive(Debug, Clone, Copy)]
pub struct UprightFootprint {
    /// Radius requiring continuous ground support.
    pub base_radius: f32,
    /// Outer radius including branches.
    pub clearance_radius: f32,
    /// Lowest branch height above the pivot.
    pub clearance_height: f32,
    /// Maximum depth to bury the pivot.
    pub max_sink: f32,
    /// Largest permitted drop under the outer footprint.
    pub max_drop: f32,
    /// Steepest supporting triangle in radians.
    pub max_slope: f32,
    /// Extra burial and clearance for rounding and asset tolerances.
    pub margin: f32,
}

/// A rectangular portion of a model in local X/Z coordinates, in nominal radii.
/// Combine several patches to describe a tapered rock or a log with two feet.
#[derive(Clone, Copy, Debug)]
pub struct ContactPatch {
    /// Offset from the pivot along the model's X and Z axes.
    pub center: Vec2,
    /// Positive half-width and half-length.
    pub half_size: Vec2,
    /// Maximum height of intersecting terrain above the buried pivot.
    pub clearance: f32,
    /// Require continuous support beneath this patch.
    pub support: bool,
}

/// Contact envelope for a rigid mesh with local +Y up. The caller controls
/// orientation and scale independently of camera and terrain refinement.
#[derive(Clone, Copy, Debug)]
pub struct OrientedFootprint<'a> {
    /// Rotation from model space to body space, including yaw.
    pub rotation: Quat,
    /// Union of support and clearance boxes. At least one must require support.
    pub patches: &'a [ContactPatch],
    /// Maximum burial along the rotated up axis.
    pub max_sink: f32,
    /// Maximum local drop from the centre over any patch.
    pub max_drop: f32,
    /// Maximum tilt and supporting ground slope from radial up in radians.
    pub max_slope: f32,
    /// Extra burial and clearance for numerical and modelling tolerances.
    pub margin: f32,
}

/// Reason a model cannot be shown at the requested site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactError {
    /// Invalid lengths, slope or camera.
    InvalidInput,
    /// The footprint may touch wave-displaced terrain.
    Shoreline,
    /// A support triangle exceeds the slope limit.
    Steep,
    /// Uncovered, folded or ambiguous ground.
    Unsupported,
    /// Burying the base would require too much depth.
    Sink,
    /// Terrain intrudes into the upper model.
    Clearance,
    /// A ledge drops away under the outer footprint.
    Edge,
}

/// Valid for this camera and displayed mesh only.
#[derive(Debug, Clone, Copy)]
pub struct GroundSeat {
    /// Body-local pivot, in nominal radii, after burial.
    pub position: Vec3,
    /// Distance below centre ground level.
    pub sink: f32,
}

#[derive(Clone, Copy)]
struct Vertex {
    fine: Vec3,
    parent: f32,
    ring: f32,
    bed: [f32; 2],
}

impl Vertex {
    fn coarse(self) -> Vec3 {
        if self.parent > 0. {
            self.fine.normalize() * self.parent
        } else {
            self.fine
        }
    }

    // Mirror surface.wesl::vertex, including its per-vertex altitude.
    fn drawn(self, eye: Vec3) -> (Vec3, f32) {
        if self.parent <= 0. {
            return (self.fine, self.bed[0]);
        }
        let delta = self.fine.normalize() - eye.normalize();
        let h = (eye.length() - self.fine.length()).max(0.001) * 0.52;
        let d = (delta.length_squared() + h * h).sqrt() / self.ring.abs();
        let t = ((d - 0.52) / (0.80 - 0.52)).clamp(0., 1.);
        let blend = t * t * (3. - 2. * t);
        (
            self.fine.lerp(self.coarse(), blend),
            self.bed[0].lerp(self.bed[1], blend),
        )
    }
}

struct Node {
    center: Vec3,
    extent: Vec3,
    range: std::ops::Range<usize>,
    children: Option<[usize; 2]>,
}

/// Immutable spatial index of the currently displayed terrain. Obtained from
/// [`crate::TerrainLod::ground`]. Bounds include both ends of each vertex morph.
#[derive(Clone)]
pub struct GroundIndex {
    shell: Option<(Arc<GroundIndex>, CapBounds)>,
    pub(crate) shoreline: f32,
    pub(crate) craters: Option<Arc<crate::deformation::Craters>>,
    mesh: Arc<GroundMesh>,
}

struct GroundMesh {
    body: Body,
    vertices: Vec<Vertex>,
    triangles: Vec<[u32; 3]>,
    nodes: Vec<Node>,
}

impl GroundIndex {
    pub(crate) fn build(mesh: &Mesh, body: Body) -> Self {
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("missing terrain UVs")
        };
        let morph = match (
            mesh.attribute(Mesh::ATTRIBUTE_COLOR),
            mesh.attribute(Mesh::ATTRIBUTE_UV_1),
        ) {
            (
                Some(VertexAttributeValues::Float32x4(c)),
                Some(VertexAttributeValues::Float32x2(p)),
            ) => Some((c, p)),
            _ => None,
        };
        let vertices = pos
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let (parent, ring, coarse) = morph.map_or((0., 0., uv[i][0]), |(c, w)| {
                    let coarse = if c[i][0] > 0. { w[i][0] } else { uv[i][0] };
                    (c[i][0], c[i][1], coarse)
                });
                Vertex {
                    fine: Vec3::from(*p),
                    parent,
                    ring,
                    bed: [uv[i][0], coarse],
                }
            })
            .collect();
        let Some(Indices::U32(ids)) = mesh.indices() else {
            panic!("missing terrain indices")
        };
        let mut index = GroundMesh {
            body,
            vertices,
            triangles: ids.as_chunks::<3>().0.to_vec(),
            nodes: Vec::new(),
        };
        // Order once by interleaved centroid coordinates. Only leaf bounds
        // need to visit the fine and coarse positions during a patch rebuild.
        fn spread(x: f32) -> u32 {
            let mut v = ((x + 1.25) * (1023. / 2.5)).clamp(0., 1023.) as u32;
            v = (v | v << 16) & 0x030000ff;
            v = (v | v << 8) & 0x0300f00f;
            v = (v | v << 4) & 0x030c30c3;
            (v | v << 2) & 0x09249249
        }
        let mut keyed: Vec<_> = index
            .triangles
            .iter()
            .map(|&t| {
                let [a, b, c] = t.map(|i| index.vertices[i as usize].fine);
                let p = (a + b + c) / 3.;
                (spread(p.x) | spread(p.y) << 1 | spread(p.z) << 2, t)
            })
            .collect();
        keyed.sort_unstable_by_key(|x| x.0);
        for (tri, (_, t)) in index.triangles.iter_mut().zip(keyed) {
            *tri = t;
        }
        index.partition(0..index.triangles.len());
        Self {
            mesh: Arc::new(index),
            shell: None,
            shoreline: 0.002,
            craters: None,
        }
    }

    // The static index already covers the whole globe. Exclude exactly
    // the source triangles replaced by the local mesh at query time.
    pub(crate) fn with_shell(mut self, base: Arc<Self>, bounds: CapBounds) -> Self {
        self.shell = Some((base, bounds));
        self
    }

    #[cfg(test)]
    pub(crate) fn verify_mesh(&self, mesh: &Mesh) {
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        assert_eq!(pos.len(), self.mesh.vertices.len());
        for (v, p) in self.mesh.vertices.iter().zip(pos) {
            assert_eq!(v.fine.to_array(), *p);
        }
        let Some(Indices::U32(ids)) = mesh.indices() else {
            panic!()
        };
        let mut original = ids.as_chunks::<3>().0.to_vec();
        let mut indexed = self.mesh.triangles.clone();
        original.sort_unstable();
        indexed.sort_unstable();
        assert_eq!(original, indexed);
    }
}

impl GroundMesh {
    fn partition(&mut self, range: std::ops::Range<usize>) -> (usize, Vec3, Vec3) {
        let id = self.nodes.len();
        self.nodes.push(Node {
            center: Vec3::ZERO,
            extent: Vec3::ZERO,
            range: range.clone(),
            children: None,
        });
        let (lo, hi) = if range.len() > 12 {
            let mid = range.start + range.len() / 2;
            let (left, l, h) = self.partition(range.start..mid);
            let (right, a, b) = self.partition(mid..range.end);
            self.nodes[id].children = Some([left, right]);
            (l.min(a), h.max(b))
        } else {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for tri in &self.triangles[range] {
                for &i in tri {
                    let v = self.vertices[i as usize];
                    let coarse = v.coarse();
                    lo = lo.min(v.fine).min(coarse);
                    hi = hi.max(v.fine).max(coarse);
                }
            }
            (lo, hi)
        };
        self.nodes[id].center = (hi + lo) * 0.5;
        self.nodes[id].extent = (hi - lo) * 0.5;
        (id, lo, hi)
    }
}

impl GroundIndex {
    /// Validate an upright model against the current view. Pass the camera position
    /// in the terrain mesh's local frame (one unit per radius). Re-evaluate every
    /// frame after [`crate::TerrainRefinement`], even without a mesh swap.
    pub fn seat(
        &self,
        direction: Dir3,
        eye: Vec3,
        shape: UprightFootprint,
    ) -> Result<GroundSeat, ContactError> {
        use ContactError::*;
        let s = shape;
        if !eye.is_finite()
            || eye.length_squared() == 0.
            || [
                s.base_radius,
                s.clearance_radius,
                s.max_sink,
                s.max_drop,
                s.clearance_height,
                s.max_slope,
                s.margin,
            ]
            .into_iter()
            .any(|n| !n.is_finite() || n < 0.)
            || s.base_radius == 0.
            || s.clearance_radius < s.base_radius
            || s.max_slope > std::f32::consts::FRAC_PI_2
        {
            return Err(InvalidInput);
        }
        let up = *direction;
        let (x, y) = up.any_orthonormal_pair();
        let frame = Mat3::from_cols(x, y, up).transpose();
        let mut contact = Contact::default();
        self.visit(eye, frame, Vec3::ZERO, s.clearance_radius, |p, shore| {
            contact.include(p, shore, s)
        })?;
        contact.finish(up, s)
    }

    /// Intersect the current terrain along a fixed body-local direction.
    /// Useful for anchoring a fallback marker. Ignores water ribbons and waves.
    pub fn terrain_point(&self, direction: Dir3, eye: Vec3) -> Option<Vec3> {
        let up = *direction;
        let (x, y) = up.any_orthonormal_pair();
        let frame = Mat3::from_cols(x, y, up).transpose();
        let mut height = None;
        self.visit(eye, frame, Vec3::ZERO, 0., |[a, b, c], _| {
            let n = (b - a).cross(c - a);
            if n.z > 0.
                && [a.cross(b).z, b.cross(c).z, c.cross(a).z]
                    .into_iter()
                    .all(|v| v >= 0.)
            {
                height = Some(n.dot(a) / n.z);
            }
            Ok(())
        })
        .ok()?;
        Some(up * height?)
    }

    /// Seat a tilted or irregular mesh on this view's triangles. The pivot
    /// follows the radial hit, then sinks along model up. Use the supplied
    /// rotation unchanged. No object or terrain is moved on failure.
    pub fn seat_oriented(
        &self,
        direction: Dir3,
        eye: Vec3,
        s: OrientedFootprint<'_>,
    ) -> Result<GroundSeat, ContactError> {
        use ContactError::*;
        if !s.rotation.is_normalized()
            || !s.patches.iter().any(|p| p.support)
            || [s.margin, s.max_sink, s.max_drop, s.max_slope]
                .iter()
                .any(|&n| !n.is_finite() || n < 0.)
            || s.max_slope >= std::f32::consts::FRAC_PI_2
            || s.patches.iter().any(|p| {
                !p.center.is_finite()
                    || !p.half_size.is_finite()
                    || p.half_size.min_element() <= 0.
                    || !p.clearance.is_finite()
                    || p.clearance < 0.
            })
        {
            return Err(InvalidInput);
        }
        let up = s.rotation * Vec3::Y;
        let slope = s.max_slope.cos();
        if up.dot(*direction) < slope {
            return Err(Steep);
        }
        let hit = self.terrain_point(direction, eye).ok_or(Unsupported)?;
        // Keep a right-handed frame for clipping and winding checks.
        let frame = Mat3::from_cols(s.rotation * Vec3::X, s.rotation * Vec3::NEG_Z, up).transpose();
        let radial = frame * *direction;
        let mut sink = s.margin;
        let mut allowed = f32::INFINITY;
        let mut low = f32::INFINITY;
        for patch in s.patches {
            let offset = patch.center * Vec2::new(1., -1.);
            let origin = hit + frame.transpose() * offset.extend(0.);
            let mut covered = 0.;
            self.visit(
                eye,
                frame,
                origin,
                patch.half_size.max_element(),
                |tri, shore| {
                    let Some((bottom, top, area)) = clip(tri, patch.half_size) else {
                        return Ok(());
                    };
                    if shore {
                        return Err(Shoreline);
                    }
                    let [a, b, c] = tri;
                    let n = (b - a).cross(c - a);
                    if n.z <= 0. {
                        return Err(Unsupported);
                    }
                    if patch.support {
                        if n.dot(radial) < slope * n.length() {
                            return Err(Steep);
                        }
                        sink = sink.max(s.margin - bottom);
                    }
                    allowed = allowed.min(patch.clearance - top - s.margin);
                    covered += area;
                    low = low.min(bottom);
                    Ok(())
                },
            )?;
            if (covered / (4. * patch.half_size.x * patch.half_size.y) - 1.).abs() > 0.001 {
                return Err(Unsupported);
            }
        }
        if sink > s.max_sink {
            return Err(Sink);
        }
        if sink > allowed {
            return Err(Clearance);
        }
        if -low > s.max_drop {
            return Err(Edge);
        }
        Ok(GroundSeat {
            position: hit - up * sink,
            sink,
        })
    }

    // Project the BVH and the current morphed triangles into the same frame.
    // Only the hemisphere facing the model's up axis can support its base.
    fn visit(
        &self,
        eye: Vec3,
        frame: Mat3,
        origin: Vec3,
        radius: f32,
        mut check: impl FnMut([Vec3; 3], bool) -> Result<(), ContactError>,
    ) -> Result<(), ContactError> {
        let [x, y, up] = frame.transpose().to_cols_array_2d().map(Vec3::from);
        self.visit_triangles(
            eye,
            |center, e| {
                let c = frame * (center - origin);

                // A radial offset barely changes the projected footprint near
                // radial up. Bound its projection to avoid pruning tilted seats.
                let mut r = radius + 1e-6;
                if let Some(field) = &self.craters {
                    let transverse = (frame * center).truncate().length() + e.length();
                    let min_len = (center.length() - e.length()).max(1e-6);
                    r += field.bound * (transverse / min_len).min(1.);
                }
                !(center.dot(up) + up.abs().dot(e) <= 0.
                    || c.x.abs() > r + x.abs().dot(e)
                    || c.y.abs() > r + y.abs().dot(e))
            },
            |drawn, shore| {
                if drawn.iter().all(|v| v.dot(up) <= 0.) {
                    return Ok(());
                }
                check(drawn.map(|v| frame * (v - origin)), shore)
            },
        )
    }

    /// First hit on the displayed terrain triangles, including camera morph
    /// and physical craters. Both the ray and the rendering eye must be in
    /// unit body coordinates. Ignores river ribbons, waves and props.
    /// For camera-independent simulation use [crate::CollisionTile::raycast].
    pub fn raycast(&self, ray: Ray3d, eye: Vec3, max_distance: f32) -> Option<crate::TerrainHit> {
        if !ray.origin.is_finite() || max_distance.is_nan() || max_distance < 0. {
            return None;
        }
        let o = ray.origin.as_dvec3();
        let d = ray.direction.as_dvec3();
        let margin = Vec3::splat(1e-6 + self.craters.as_ref().map_or(0., |c| c.bound));
        let mut hit = None;
        let mut far = max_distance as f64;
        self.visit_triangles(
            eye,
            |center, ext| {
                crate::collision::Bounds {
                    lo: center - ext - margin,
                    hi: center + ext + margin,
                }
                .intersects(o, d, max_distance as f64)
            },
            |tri, _| {
                if let Some(next) = crate::collision::intersection(tri, o, d, far) {
                    far = next.distance as f64;
                    hit = Some(next);
                }
                Ok(())
            },
        )
        .ok()?;
        hit
    }

    fn visit_triangles(
        &self,
        eye: Vec3,
        intersects: impl Fn(Vec3, Vec3) -> bool,
        mut check: impl FnMut([Vec3; 3], bool) -> Result<(), ContactError>,
    ) -> Result<(), ContactError> {
        if !eye.is_finite() || eye.length_squared() == 0. {
            return Err(ContactError::InvalidInput);
        }
        // Volcanic planets clip submerged beds but skip wave displacement.
        let shoreline = self.shoreline;
        for (part, cut) in
            std::iter::once((self, None)).chain(self.shell.as_ref().map(|(s, b)| (&**s, Some(b))))
        {
            let part = &part.mesh;
            let mut stack = [0usize; usize::BITS as usize];
            let mut len = 1;
            while len > 0 {
                len -= 1;
                let node = &part.nodes[stack[len]];
                if !intersects(node.center, node.extent) {
                    continue;
                }
                if let Some(children) = node.children {
                    // Median splits bound the traversal stack by the bit
                    // width of the triangle count, even at the seam.
                    stack[len..len + 2].copy_from_slice(&children);
                    len += 2;
                    continue;
                }
                for tri in &part.triangles[node.range.clone()] {
                    let vertices = tri.map(|i| part.vertices[i as usize]);
                    if cut.is_some_and(|b| b.contains(vertices.map(|v| v.fine))) {
                        continue;
                    }
                    let mut shore = part.body == Body::Planet
                        && vertices.iter().any(|v| v.bed[0].min(v.bed[1]) < shoreline);
                    let drawn = vertices.map(|v| {
                        let (pos, bed) = v.drawn(eye);
                        let Some(field) = &self.craters else {
                            return pos;
                        };
                        let dir = pos.normalize();
                        let offset = field.offset(dir);
                        if offset == 0. {
                            return pos;
                        }
                        if part.body == Body::Planet {
                            shore |= bed + offset < shoreline;
                            pos + dir * ((bed + offset).max(0.) - bed.max(0.))
                        } else {
                            pos + dir * offset
                        }
                    });
                    check(drawn, shore)?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct Contact {
    center: Option<f32>,
    support_area: f32,
    base_low: Option<f32>,
    outer: Option<(f32, f32)>,
}

impl Contact {
    fn include(
        &mut self,
        p: [Vec3; 3],
        shore: bool,
        s: UprightFootprint,
    ) -> Result<(), ContactError> {
        use ContactError::*;
        let Some((lo, hi, _)) = clip(p, Vec2::splat(s.clearance_radius)) else {
            return Ok(());
        };
        if shore {
            return Err(Shoreline);
        }
        self.outer = Some(self.outer.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi))));
        let [a, b, c] = p;
        let n = (b - a).cross(c - a);
        if n.z <= 0. {
            return Err(Unsupported);
        }
        if let Some((low, _, area)) = clip(p, Vec2::splat(s.base_radius)) {
            if n.z < s.max_slope.cos() * n.length() {
                return Err(Steep);
            }
            self.support_area += area;
            self.base_low = Some(self.base_low.map_or(low, |z| z.min(low)));
            if [a.cross(b).z, b.cross(c).z, c.cross(a).z]
                .into_iter()
                .all(|z| z >= 0.)
            {
                let height = n.dot(a) / n.z;
                if self.center.is_some_and(|h| (height - h).abs() > 1e-6) {
                    return Err(Unsupported);
                }
                self.center = Some(height);
            }
        }
        Ok(())
    }

    fn finish(self, up: Vec3, s: UprightFootprint) -> Result<GroundSeat, ContactError> {
        use ContactError::*;
        let h = self.center.ok_or(Unsupported)?;
        if (self.support_area / (4. * s.base_radius.powi(2)) - 1.).abs() > 0.001 {
            return Err(Unsupported);
        }
        let sink = (h - self.base_low.ok_or(Unsupported)?).max(0.) + s.margin;
        let (low, high) = self.outer.ok_or(Unsupported)?;
        if sink > s.max_sink {
            return Err(Sink);
        }
        if high - h + sink + s.margin > s.clearance_height {
            return Err(Clearance);
        }
        if h - low > s.max_drop {
            return Err(Edge);
        }
        Ok(GroundSeat {
            position: up * (h - sink),
            sink,
        })
    }
}

// Clip against a rectangle in the tangent plane. A triangle may
// span the entire square without having a single vertex inside it.
fn clip(tri: [Vec3; 3], half: Vec2) -> Option<(f32, f32, f32)> {
    let mut points = [Vec3::ZERO; 8];
    points[..3].copy_from_slice(&tri);
    let mut len = 3;
    for (axis, r) in [
        (Vec3::X, half.x),
        (Vec3::NEG_X, half.x),
        (Vec3::Y, half.y),
        (Vec3::NEG_Y, half.y),
    ] {
        let input = points;
        let mut prev = input[len - 1];
        let mut d = prev.dot(axis) - r;
        let mut count = 0;
        for &next in &input[..len] {
            let f = next.dot(axis) - r;
            if (d > 0.) != (f > 0.) {
                points[count] = prev.lerp(next, d / (d - f));
                count += 1;
            }
            if f <= 0. {
                points[count] = next;
                count += 1;
            }
            prev = next;
            d = f;
        }
        if count == 0 {
            return None;
        }
        len = count;
    }
    let mut lo = points[0].z;
    let mut hi = lo;
    let mut area = 0.;
    let mut prev = points[len - 1];
    for &p in &points[..len] {
        lo = lo.min(p.z);
        hi = hi.max(p.z);
        area += prev.cross(p).z;
        prev = p;
    }
    Some((lo, hi, area * 0.5))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ContactError::*;
    use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology};

    const TREE: UprightFootprint = UprightFootprint {
        base_radius: 0.001,
        clearance_radius: 0.004,
        clearance_height: 0.003,
        max_sink: 0.001,
        max_drop: 0.004,
        max_slope: 0.61,
        margin: 0.00001,
    };

    // A strip crossing +Z. Extra columns exercise the spatial index.
    fn strip(profile: impl Fn(f32) -> f32) -> Mesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for i in 0..=40 {
            let x = (i as f32 - 20.5) * 0.0005;
            for y in [-0.01, 0.01] {
                vertices.push([x, y, 1.01 + profile(x)]);
            }
            let j = i * 2;
            if i < 40 {
                indices.extend([j, j + 2, j + 1, j + 1, j + 2, j + 3]);
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.01, 0.]; vertices.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vertices)
        .with_inserted_indices(Indices::U32(indices))
    }

    #[test]
    fn dry_volcanic_shore_accepts_low_ground_but_rejects_submerged_beds() {
        for elevation in [0.001, -0.001] {
            let mut mesh = strip(|_| 0.);
            mesh.insert_attribute(
                Mesh::ATTRIBUTE_UV_0,
                vec![[elevation, 0.]; mesh.count_vertices()],
            );
            let mut index = GroundIndex::build(&mesh, Body::Planet);
            let eye = Vec3::Z * 1.25;
            assert_eq!(index.seat(Dir3::Z, eye, TREE).unwrap_err(), Shoreline);
            index.shoreline = 0.;
            assert_eq!(index.seat(Dir3::Z, eye, TREE).is_ok(), elevation > 0.);
        }
    }

    #[test]
    fn tilted_rock_tracks_plane_and_rejects_steep_or_missing_support() {
        let eye = Vec3::Z * 1.25;
        let mesh = strip(|x| x * 0.5);
        let ground = GroundIndex::build(&mesh, Body::Planet);
        let normal = Vec3::new(-0.5, 0., 1.).normalize();
        let base = ContactPatch {
            center: Vec2::ZERO,
            half_size: Vec2::new(0.002, 0.001),
            support: true,
            clearance: 0.0002,
        };
        let shape = OrientedFootprint {
            rotation: Quat::from_rotation_arc(Vec3::Y, normal),
            patches: &[base],
            max_sink: 0.0001,
            max_drop: 0.0002,
            max_slope: 0.6,
            margin: 0.00001,
        };
        let seat = ground.seat_oriented(Dir3::Z, eye, shape).unwrap();
        assert!((seat.sink - shape.margin).abs() < 1e-6);
        assert!(seat.position.distance(Vec3::Z * 1.01 - normal * seat.sink) < 1e-6);
        assert_eq!(
            ground
                .seat_oriented(
                    Dir3::Z,
                    eye,
                    OrientedFootprint {
                        max_slope: 0.2,
                        ..shape
                    }
                )
                .unwrap_err(),
            Steep
        );
        assert_eq!(
            ground
                .seat_oriented(
                    Dir3::Z,
                    eye,
                    OrientedFootprint {
                        patches: &[],
                        ..shape
                    }
                )
                .unwrap_err(),
            InvalidInput
        );
    }

    #[test]
    fn log_feet_require_support_and_middle_requires_clearance() {
        let foot = ContactPatch {
            center: Vec2::new(-0.003, 0.),
            half_size: Vec2::splat(0.0005),
            support: true,
            clearance: 0.001,
        };
        let patches = [
            foot,
            ContactPatch {
                center: -foot.center,
                ..foot
            },
            ContactPatch {
                center: Vec2::ZERO,
                half_size: Vec2::new(0.0025, 0.0005),
                support: false,
                clearance: 0.0005,
            },
        ];
        let log = OrientedFootprint {
            rotation: Quat::from_rotation_arc(Vec3::Y, Vec3::Z),
            patches: &patches,
            max_sink: 0.00025,
            max_drop: 0.005,
            max_slope: 0.7,
            margin: 0.00001,
        };
        let test = |mesh: Mesh| {
            GroundIndex::build(&mesh, Body::Planet).seat_oriented(Dir3::Z, Vec3::Z * 1.25, log)
        };
        assert!(test(strip(|_| 0.)).is_ok());
        assert_eq!(
            test(strip(|x| if x > 0.002 { -0.002 } else { 0. })).unwrap_err(),
            Sink
        );
        assert_eq!(
            test(strip(|x| if x > 0.001 && x < 0.002 { 0.002 } else { 0. })).unwrap_err(),
            Clearance
        );
    }

    #[test]
    fn scripted_zoom_rejects_cliffs_spikes_ridges_and_water() {
        let mut water = strip(|_| 0.);
        water.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0., 0.]; water.count_vertices()]);
        let ramp = |angle: f32| strip(|x| x * angle.to_radians().tan());
        for (mesh, expected) in [
            (ramp(0.), None),
            (ramp(30.), None),
            (ramp(60.), Some(Steep)),
            (
                strip(|x| if x > 0.002 { 0.009 } else { 0. }),
                Some(Clearance),
            ),
            (strip(|x| if x > 0.002 { -0.009 } else { 0. }), Some(Edge)),
            (
                strip(|x| if x.abs() > 0.002 { -0.009 } else { 0. }),
                Some(Edge),
            ),
            (
                strip(|x| {
                    if (0.0016..0.0019).contains(&x) {
                        0.008
                    } else {
                        0.
                    }
                }),
                Some(Clearance),
            ),
            (water, Some(Shoreline)),
        ] {
            let index = GroundIndex::build(&mesh, Body::Planet);
            for frame in 0..=40 {
                let eye = Vec3::new(0.005, 0., 1.02 + frame as f32 * 0.02);
                let result = index.seat(Dir3::Z, eye, TREE);
                assert_eq!(result.err(), expected);
                if let Ok(seat) = result {
                    assert!((seat.position.z + seat.sink - 1.01).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn mixed_morph_matches_independent_ray_across_zoom_and_reversal() {
        let points = [
            Vec3::new(-0.03, -0.02, 1.01),
            Vec3::new(0.03, -0.02, 1.015),
            Vec3::new(0., 0.04, 1.012),
        ];
        let rings = [0.08, -0.12, 0.18];
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points.to_vec())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.01, 0.]; 3])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.01, 0.]; 3])
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_COLOR,
            rings.map(|r| [1.006, r, 0., 0.]).to_vec(),
        )
        .with_inserted_indices(Indices::U32(vec![0, 1, 2]));
        let index = GroundIndex::build(&mesh, Body::Planet);
        for frame in 0..=160 {
            let eye = Vec3::new(0.01, 0., 1.025 + (frame as f32 - 80.).abs() * 0.005);
            let mut drawn = points;
            for (v, ring) in drawn.iter_mut().zip(rings) {
                let p = v.as_dvec3();
                let camera = eye.as_dvec3();
                let altitude = (camera.length() - p.length()).max(0.001) * 0.52;
                let d = p.normalize().distance(camera.normalize()).hypot(altitude);
                let t = ((d / ring.abs() as f64 - 0.52) / 0.28).clamp(0., 1.);
                *v = p
                    .lerp(p.normalize() * 1.006, t * t * (3. - 2. * t))
                    .as_vec3();
            }
            let [a, b, c] = drawn.map(|v| v.as_dvec3());
            let normal = (b - a).cross(c - a).normalize();
            let height = a.dot(normal) / normal.z;
            let seat = index.seat(Dir3::Z, eye, TREE).unwrap();
            let expected = Vec3::Z * height as f32;
            let ray = Ray3d::new(eye, Dir3::new(expected - eye).unwrap());
            let hit = index.raycast(ray, eye, 1.).unwrap();
            assert!(hit.point.distance(expected) < 5e-7);
            assert!(index.raycast(ray, eye, hit.distance * 0.9).is_none());
            assert!((height - (seat.position.z + seat.sink) as f64).abs() < 5e-7);
        }
    }

    #[test]
    fn wall_cuts_through_crown_only_between_morph_endpoints() {
        // Both endpoint surfaces are flat. The outer vertices delay their
        // collapse, leaving a temporary ridge above the already lowered base.
        let mut mesh = strip(|_| 0.);
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        let parents: Vec<_> = pos
            .iter()
            .map(|&p| {
                let v = Vec3::from(p);
                let ring = if v.x > 0.002 { 0.18 } else { 0.06 };
                [v.length() * 1.004 / 1.01, ring, 0., 0.]
            })
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, parents);
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_UV_1,
            vec![[0.004, 0.]; mesh.count_vertices()],
        );
        let index = GroundIndex::build(&mesh, Body::Planet);
        let at = |altitude| index.seat(Dir3::Z, Vec3::Z * altitude, TREE);
        assert!(at(1.03).is_ok());
        assert_eq!(at(1.16).unwrap_err(), Clearance);
        assert!(at(1.4).is_ok());
    }

    #[test]
    fn partial_support_and_excess_burial_are_rejected() {
        let mesh = strip(|x| x * 0.4);
        let index = GroundIndex::build(&mesh, Body::Planet);
        let eye = Vec3::Z * 1.2;
        let shallow = UprightFootprint {
            max_sink: 0.0001,
            ..TREE
        };
        assert_eq!(index.seat(Dir3::Z, eye, shallow).unwrap_err(), Sink);
        let edge = Dir3::new(Vec3::new(0.0096, 0., 1.01)).unwrap();
        assert_eq!(index.seat(edge, eye, TREE).unwrap_err(), Unsupported);
        let invalid = UprightFootprint {
            base_radius: f32::NAN,
            ..TREE
        };
        assert_eq!(index.seat(Dir3::Z, eye, invalid).unwrap_err(), InvalidInput);
    }

    #[test]
    fn probes_use_bed_and_handle_poles() {
        let mut world = crate::World::default();
        world.profile.water.runoff = 0.;
        for body in [Body::Moon, Body::Planet] {
            let sampler = world.sampler(body);
            for direction in [Dir3::Y, Dir3::NEG_Y, Dir3::X] {
                let probe = sampler.probe(direction, 0.001).unwrap();
                assert_eq!(probe.site, sampler.site(direction));
                assert!(probe.normal.dot(*direction) > 0.);
                assert!(probe.max_depth >= probe.site.depth);
                assert_eq!(probe.moisture.is_some(), body == Body::Planet);
            }
            assert!(sampler.probe(Dir3::Y, 0.).is_none());
        }
    }
}
