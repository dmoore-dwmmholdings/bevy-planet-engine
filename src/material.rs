use crate::{Profile, detail_tile};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
    shader::ShaderRef,
};

#[derive(ShaderType, Clone, Debug)]
pub struct Climate {
    sky: Vec4,
    climate: Vec4,
    style: Vec4,
    colors: [Vec4; 8],
}

impl From<Profile> for Climate {
    fn from(p: Profile) -> Self {
        let rgb = |c: u32| {
            let linear = LinearRgba::from(Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8));
            Vec3::new(linear.red, linear.green, linear.blue)
        };
        Self {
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

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct Surface {
    #[uniform(0)]
    pub center_radius: Vec4,
    #[uniform(1)]
    pub sun_layer: Vec4,
    #[uniform(2)]
    pub weather: Vec4,
    #[texture(3)]
    #[sampler(4)]
    pub detail: Handle<Image>,
    #[uniform(5)]
    pub inverse_rotation: Vec4,
    #[uniform(6)]
    pub climate: Climate,
    #[texture(7, dimension = "3d")]
    #[sampler(8)]
    pub volume: Handle<Image>,
    #[uniform(9)]
    pub forecast: crate::WeatherFrame,
    #[uniform(10)]
    pub ocean: crate::Ocean,
    #[storage(11, read_only)]
    pub rivers: Handle<bevy::render::storage::ShaderBuffer>,
    pub planet: Option<crate::World>,
    pub blend: bool,
}
impl Material for Surface {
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
