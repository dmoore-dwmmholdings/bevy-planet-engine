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
    pub blend: bool,
}
impl Material for Surface {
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
