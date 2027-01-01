use crate::{Profile, detail_tile};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};

/// Embed the spherical shader for custom renderers using [`Surface`] directly.
/// [`crate::PlanetPlugin`] calls this automatically after asset registration.
pub fn register_surface_shader(app: &mut App) {
    bevy::asset::embedded_asset!(app, "surface.wesl");
}

/// Packed linear colors and atmosphere controls derived from a [`Profile`].
#[derive(ShaderType, Clone, Debug, PartialEq)]
pub struct Climate {
    sky: Vec4,
    climate: Vec4,
    style: Vec4,
    colors: [Vec4; 8],
    cursor: Vec2,
    light_radii: Vec2,
    brightness: f32,
    prop: Vec4,
    canopy_axes: [Vec4; 2],
    water_focus: Vec4,
}

impl Climate {
    pub(crate) fn set_deformation(&mut self, start: f32) {
        self.style.w = start;
    }

    pub(crate) fn set_canopy(&mut self, axes: [Vec4; 2]) {
        self.canopy_axes = axes;
    }
    // Match the volcanic branch and shore_limit() in surface.wesl.
    pub(crate) fn shore_limit(&self, ocean: &crate::Ocean) -> f32 {
        if self.style.x == crate::Preset::Volcanic as u8 as f32 {
            0.
        } else {
            (ocean.tide[0].w / ocean.scale.x.max(1.)).max(0.002)
        }
    }

    pub(crate) fn set_prop(&mut self, color: Vec3) {
        // Props never sample terrain-only overlays.
        self.set_canopy([Vec4::ZERO; 2]);
        self.set_deformation(0.);
        self.style.z = 0.;
        self.water_focus = Vec4::ZERO;
        self.prop = color.extend(1.);
    }

    pub(crate) fn set_river_ring(&mut self, (radius, focus): (f32, Vec4)) {
        self.water_focus = focus;
        self.style.z = radius;
    }

    // Use the existing per-frame upload, independent of terrain and material creation.
    pub(crate) fn set_light(&mut self, light: crate::SurfaceLight) {
        self.cursor = light.cursor.unwrap_or_default();
        self.light_radii = Vec2::new(light.screen_radius, light.max_ground_radius);
        self.brightness = if light.cursor.is_some()
            && self.cursor.is_finite()
            && self.light_radii.is_finite()
            && self.light_radii.min_element() > 0.
            && light.brightness.is_finite()
        {
            light.brightness.max(0.)
        } else {
            0.
        };
    }
}

impl From<Profile> for Climate {
    fn from(p: Profile) -> Self {
        let rgb = |c: u32| {
            let linear = LinearRgba::from(Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8));
            Vec3::new(linear.red, linear.green, linear.blue)
        };
        Self {
            cursor: Vec2::ZERO,
            light_radii: Vec2::ZERO,
            brightness: 0.,
            prop: Vec4::ZERO,
            canopy_axes: [Vec4::ZERO; 2],
            water_focus: Vec4::ZERO,
            sky: rgb(p.sky).extend(p.density.clamp(0., 3.)),
            climate: Vec4::new(
                p.temperature,
                p.moisture,
                p.clouds.clamp(0., 2.),
                p.roughness.clamp(0., 2.),
            ),
            style: Vec4::new(p.palette as u8 as f32, p.terrain as u8 as f32, 0., 0.),
            colors: p.palette.colors().map(|c| rgb(c).extend(1.)),
        }
    }
}

/// Material shared by generated body surfaces, the atmosphere and the starfield.
#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Surface {
    /// World center and effective radius.
    #[uniform(0)]
    pub center_radius: Vec4,
    /// Body-local light direction and shader layer selector.
    #[uniform(1)]
    pub sun_layer: Vec4,
    /// Animation seconds, cloud mode or star activity, seed offset and kelvin.
    /// Cloud modes are 0 off, 1 full, 2 fast, 3 full with a separate air pass.
    /// Mode 3 is reserved for the cinematic's four-sample HDR pipeline.
    #[uniform(2)]
    pub weather: Vec4,
    /// Tiled rock slope and tone texture.
    #[texture(3)]
    #[sampler(4)]
    pub detail: Handle<Image>,
    /// Quaternion taking world directions into body space.
    #[uniform(5)]
    pub inverse_rotation: Vec4,
    /// Climate and biome palette uniforms.
    #[uniform(6)]
    pub climate: Climate,
    /// Shared three-dimensional noise texture for clouds.
    #[texture(7, dimension = "3d")]
    #[sampler(8)]
    pub volume: Handle<Image>,
    /// Current pressure systems and cloud layers.
    #[uniform(9)]
    pub forecast: crate::WeatherFrame,
    /// Wave and tide uniforms for the current tick.
    #[uniform(10)]
    pub ocean: crate::Ocean,
    /// Optional canopy coverage and indexed terrain marks. River flow lives in the mesh.
    #[storage(11, read_only)]
    pub rivers: Handle<bevy::render::storage::ShaderBuffer>,
    /// Independent tread table. Use the same empty buffer as rivers at initialization.
    #[storage(14, read_only)]
    pub treads: Handle<bevy::render::storage::ShaderBuffer>,
    /// Peak elevations for cloud clearance, shared by ground and sky.
    #[texture(12)]
    #[sampler(13)]
    pub relief: Option<Handle<Image>>,
    /// CPU recipe used by the river system on the ground layer.
    pub planet: Option<crate::World>,
    /// Enable straight-alpha blending for atmosphere or corona.
    pub blend: bool,
}
impl Material for Surface {
    // Use the same displacement code for depth, normal and shadow passes.
    fn prepass_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn specialize(
        _: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        let vertex = &mut descriptor.vertex;
        // Depth-only pipelines normally skip normals. Water stores its
        // projected radius there, so bind the same buffer field in both passes.
        if vertex.shader_defs.contains(&"PREPASS_PIPELINE".into())
            && !vertex.shader_defs.contains(&"VERTEX_NORMALS".into())
            && layout.0.contains(Mesh::ATTRIBUTE_NORMAL)
            && layout.0.contains(Mesh::ATTRIBUTE_UV_1)
            && !layout.0.contains(Mesh::ATTRIBUTE_COLOR)
        {
            let normal = layout
                .0
                .get_layout(&[Mesh::ATTRIBUTE_NORMAL.at_shader_location(3)])?;
            vertex.buffers[0].attributes.extend(normal.attributes);
            vertex.shader_defs.extend([
                "NORMAL_PREPASS_OR_DEFERRED_PREPASS".into(),
                "VERTEX_NORMALS".into(),
            ]);
        }
        Ok(())
    }

    fn vertex_shader() -> ShaderRef {
        Self::fragment_shader()
    }
    fn fragment_shader() -> ShaderRef {
        "embedded://bevy_planet_engine/surface.wesl".into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.blend {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }
}

/// Draw the far side of the atmosphere. This stays visible when the camera
/// enters the shell, and opaque terrain naturally occludes the far side.
pub fn atmosphere_mesh() -> Mesh {
    let mut shell = Sphere::new(1.0).mesh().ico(54).unwrap();
    shell.invert_winding().unwrap();
    shell
}

/// Generate the repeating normal and albedo detail texture.
pub fn rock_map() -> Image {
    let mut image = Image::new(
        Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        detail_tile(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// A shared 1 MiB toroidal volume. R/G contain independent, band-limited
/// gradient noise and B/A contain inverted cellular distances at two scales.
pub fn cloud_map() -> Image {
    use crate::noise::{periodic, unit};
    const N: u32 = 64;
    fn cells(p: Vec3, n: i32) -> f32 {
        let p = p * n as f32;
        let base = p.floor().as_ivec3();
        let mut best = 1.;
        for z in -1..=1 {
            for y in -1..=1 {
                for x in -1..=1 {
                    let cell = base + IVec3::new(x, y, z);
                    let c = cell.rem_euclid(IVec3::splat(n)).as_uvec3();
                    let id = c.x + 32 * c.y + 1024 * c.z;
                    let point = cell.as_vec3()
                        + 0.08
                        + 0.84 * Vec3::new(unit(id ^ 814), unit(id ^ 61434), unit(id ^ 13748));
                    best = f32::min(best, p.distance_squared(point));
                }
            }
        }
        1. - best.sqrt()
    }
    let mut bytes = Vec::with_capacity((N * N * N * 4) as usize);
    for z in 0..N {
        for y in 0..N {
            for x in 0..N {
                let p = (Vec3::new(x as f32, y as f32, z as f32) + 0.5) / N as f32;
                let band = |seed| {
                    0.5 + 0.52 * periodic(p * 6., seed, 6)
                        + 0.27 * periodic(p * 12., seed + 1, 12)
                        + 0.13 * periodic(p * 24., seed + 2, 24)
                };
                bytes.extend(
                    [band(76), band(255), cells(p, 7), cells(p, 15)]
                        .map(|v| (v * 255.).round() as u8),
                );
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: N,
        },
        TextureDimension::D3,
        bytes,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

// Octahedral projection matches mountain_height in surface.wesl. An atlas
// of high points stays fixed as the camera refines the terrain mesh.
const SIDE: usize = 256;
fn texel(p: Vec3) -> (usize, usize) {
    let mut xy = p.xy() / p.abs().element_sum();
    if p.z < 0. {
        xy = (Vec2::ONE - xy.yx().abs()) * xy.signum();
    }
    let pixel = ((xy * 0.5 + 0.5) * SIDE as f32)
        .as_uvec2()
        .min(UVec2::splat(SIDE as u32 - 1));
    (pixel.x as usize, pixel.y as usize)
}

/// Encode the maximum local relief of a unit planet mesh. A one-texel
/// dilation keeps bilinear samples above the summit, even on a cell edge.
pub fn cloud_relief(mesh: &Mesh) -> Image {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(points)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("Expected planet mesh positions");
    };
    // White represents sea level, including the fallback for non-planets.
    let mut bins = vec![255u8; SIDE * SIDE];
    for point in points {
        let p = Vec3::from(*point);
        let h = p.length() - 1.;
        if h <= 0.001 {
            continue;
        }
        let (x, y) = texel(p);
        let cell = &mut bins[y * SIDE + x];
        *cell = (*cell).min((255. - h * 3000.).floor() as u8);
    }
    let mut pixels = bins.clone();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let value = bins[y * SIDE + x];
            if value == 255 {
                continue;
            }
            for row in y.saturating_sub(1)..=(y + 1).min(SIDE - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(SIDE - 1) {
                    let cell = &mut pixels[row * SIDE + col];
                    *cell = (*cell).min(value);
                }
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: SIDE as u32,
            height: SIDE as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        pixels,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_band_matches_palette_and_tides() {
        let mut ocean = crate::Ocean::default();
        ocean.scale.x = 100_000.;
        let climate = Climate::from(Profile::default());
        assert_eq!(climate.shore_limit(&ocean), 0.002);
        ocean.tide[0].w = 400.;
        assert_eq!(climate.shore_limit(&ocean), 0.004);
        let volcanic = Climate::from(crate::Preset::Volcanic.world(42).profile);
        assert_eq!(volcanic.shore_limit(&ocean), 0.);
    }

    #[test]
    fn prop_and_canopy_overrides_are_local_to_the_body_material() {
        let mut ground = Climate::from(Profile::default());
        ground.set_light(crate::SurfaceLight {
            cursor: Some(Vec2::splat(500.)),
            ..default()
        });
        let axes = [Vec4::X, Vec4::Z];
        ground.set_canopy(axes);
        let mut prop = ground.clone();
        prop.set_prop(Vec3::new(0.2, 0.4, 0.6));
        assert_eq!(prop.prop, Vec4::new(0.2, 0.4, 0.6, 1.));
        assert_eq!(ground.prop, Vec4::ZERO);
        assert_eq!(ground.canopy_axes, axes);
        assert_eq!(prop.cursor, ground.cursor);
        assert_eq!(prop.brightness, ground.brightness);
        let reset = Climate::from(Profile::default());
        assert_eq!(reset.canopy_axes, [Vec4::ZERO; 2]);
    }

    #[test]
    fn cursor_light_preserves_physical_pixels_and_switches_off() {
        let mut climate = Climate::from(Profile::default());
        let mut light = crate::SurfaceLight::default();
        climate.set_light(light);
        assert_eq!(climate.brightness, 0.);
        for pixel in [Vec2::ZERO, Vec2::new(1280.25, 752.5)] {
            light.cursor = Some(pixel);
            climate.set_light(light);
            assert_eq!(climate.cursor, pixel);
            assert_eq!(climate.light_radii, Vec2::new(0.1, 0.15));
            assert_eq!(climate.brightness, 0.55);
        }
        light.cursor = None;
        climate.set_light(light);
        assert_eq!(climate.brightness, 0.);
    }

    #[test]
    fn invalid_beam_settings_disable_the_light() {
        let mut climate = Climate::from(Profile::default());
        let light = crate::SurfaceLight {
            cursor: Some(Vec2::ONE),
            ..default()
        };
        for invalid in [
            crate::SurfaceLight {
                screen_radius: 0.,
                ..light
            },
            crate::SurfaceLight {
                max_ground_radius: -1.,
                ..light
            },
            crate::SurfaceLight {
                brightness: f32::INFINITY,
                ..light
            },
            crate::SurfaceLight {
                cursor: Some(Vec2::NAN),
                ..light
            },
        ] {
            climate.set_light(invalid);
            assert_eq!(climate.brightness, 0.);
        }
    }

    #[test]
    fn cloud_relief_covers_summits_on_both_hemispheres() {
        let mesh = crate::World::default().mesh(crate::Body::Planet, 56);
        let bytes = cloud_relief(&mesh).data.unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(points)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!()
        };
        let mut peaks = [0; 2];
        for p in points {
            let p = Vec3::from(*p);
            if p.length() < 1.02 {
                continue;
            }
            let (x, y) = texel(p);
            for row in y.saturating_sub(1)..=(y + 1).min(SIDE - 1) {
                for col in x.saturating_sub(1)..=(x + 1).min(SIDE - 1) {
                    assert!((255 - bytes[row * SIDE + col]) as f32 / 3000. >= p.length() - 1.);
                }
            }
            peaks[(p.z > 0.) as usize] += 1;
        }
        assert!(peaks.iter().all(|&n| n > 0));
    }
}
