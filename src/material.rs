use crate::detail_tile;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat},
    shader::ShaderRef,
};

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
