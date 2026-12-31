//! Bound the expensive scene pass in physical pixels, including on HiDPI
//! displays. Keep the window and its aspect ratio intact.
use bevy::{
    camera::{RenderTarget, visibility::RenderLayers},
    core_pipeline::tonemapping::Tonemapping,
    prelude::*,
    render::render_resource::TextureFormat,
};
use bevy_planet_engine::CloudQuality;

pub fn install(app: &mut App, native: bool) {
    app.insert_resource(if native {
        CloudQuality::Full
    } else {
        CloudQuality::Fast
    })
    .add_systems(PostStartup, setup)
    .add_systems(Update, fit_window);
}

const DISPLAY: RenderLayers = RenderLayers::layer(1);

#[derive(Component)]
struct Screen;

fn scene_size(physical: UVec2, quality: CloudQuality) -> UVec2 {
    if quality == CloudQuality::Full {
        return physical.max(UVec2::ONE);
    }
    let pixels = physical.as_vec2().max(Vec2::ONE);
    let scale = (1280. * 800. / (pixels.x * pixels.y)).sqrt().min(1.);
    (pixels * scale).round().as_uvec2().max(UVec2::ONE)
}

fn scene_texture(size: UVec2) -> Image {
    Image::new_target_texture(size.x, size.y, TextureFormat::Bgra8UnormSrgb, None)
}

fn setup(
    quality: Res<CloudQuality>,
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    window: Single<&Window>,
    scene: Single<(Entity, &mut Camera, &mut Camera3d)>,
) {
    let image = images.add(scene_texture(scene_size(window.physical_size(), *quality)));
    let (id, mut view, mut camera3d) = scene.into_inner();
    view.order = -1;
    let mut camera = commands.entity(id);
    camera.insert(RenderTarget::from(image.clone()));
    if *quality == CloudQuality::Full {
        use bevy::render::render_resource::TextureUsages;
        camera3d.depth_texture_usages =
            (TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING).into();
        camera.insert(Msaa::Sample4);
    } else {
        camera.insert(Msaa::Off);
    }
    commands.spawn((Camera2d, Msaa::Off, Tonemapping::None, DISPLAY));
    commands.spawn((
        Screen,
        Sprite {
            custom_size: Some(window.size()),
            ..Sprite::from_image(image)
        },
        DISPLAY,
    ));
}

fn fit_window(
    quality: Res<CloudQuality>,
    window: Single<&Window>,
    mut screen: Single<&mut Sprite, With<Screen>>,
    mut images: ResMut<Assets<Image>>,
) {
    let size = window.physical_size();
    if size.min_element() == 0 {
        return;
    }
    let target = scene_size(size, *quality);
    if images
        .get(&screen.image)
        .is_some_and(|img| img.size() != target)
    {
        images
            .insert(screen.image.id(), scene_texture(target))
            .unwrap();
    }
    if screen.custom_size != Some(window.size()) {
        screen.custom_size = Some(window.size());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_budget_respects_small_windows_and_high_dpi_aspect() {
        let small = UVec2::new(960, 540);
        assert_eq!(scene_size(small, CloudQuality::Fast), small);
        assert_eq!(
            scene_size(UVec2::new(2880, 1800), CloudQuality::Fast),
            UVec2::new(1280, 800)
        );
        for size in [UVec2::new(2880, 1714), UVec2::new(1080, 2340)] {
            assert_eq!(scene_size(size, CloudQuality::Full), size);
            let scaled = scene_size(size, CloudQuality::Fast);
            assert!(scaled.x * scaled.y <= 1_026_000);
            assert!(
                (scaled.x as f32 / scaled.y as f32 - size.x as f32 / size.y as f32).abs() < 0.002
            );
        }
    }
}
