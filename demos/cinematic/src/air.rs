//! Resolve atmospheric scattering once per covered pixel, after opaque MSAA.
//! The cinematic has one HDR perspective view and at most one visible
//! cloudy planet. Leave sky, rivers with separate materials, props and
//! other bodies on the forward path. Both paths run the same integral.
use bevy::{
    core_pipeline::{Core3dSystems, FullscreenShader, schedule::Core3d},
    pbr::PreparedMaterial,
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        erased_render_asset::ErasedRenderAssets,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        material_bind_groups::MaterialBindGroupAllocators,
        render_resource::{
            binding_types::{texture_2d, texture_2d_multisampled, uniform_buffer},
            *,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        view::{ViewDepthStencilTexture, ViewTarget, ViewUniform, ViewUniformOffset, ViewUniforms},
    },
};
use bevy_planet_engine::{TerrainLod, material::Surface};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default, Clone, Resource, ExtractResource)]
#[extract_app(RenderApp)]
struct Air {
    surface: Option<AssetId<Surface>>,
    // Keep forward rendering until the asynchronous pipeline is ready.
    ready: Arc<AtomicBool>,
}

pub fn install(app: &mut App) {
    app.init_resource::<Air>()
        .add_plugins(ExtractResourcePlugin::<Air>::default())
        .add_systems(Last, select);
    app.sub_app_mut(RenderApp)
        .add_systems(RenderStartup, init)
        .add_systems(
            Core3d,
            resolve
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::EarlyPostProcess),
        );
}

fn select(
    mut air: ResMut<Air>,
    bodies: Query<(&InheritedVisibility, &MeshMaterial3d<Surface>), With<TerrainLod>>,
    mut materials: ResMut<Assets<Surface>>,
) {
    air.surface = None;
    if !air.ready.load(Ordering::Relaxed) {
        return;
    }
    // illuminate resets the mode in PostUpdate. Tag only the active
    // ground material for this frame, after all body and LOD changes.
    for (visible, handle) in &bodies {
        if !visible.get() {
            continue;
        }
        let Some(surface) = materials.get(&handle.0) else {
            continue;
        };
        if surface.sun_layer.w == 0. && surface.weather.y == 1. && surface.forecast.state.w > 0. {
            air.surface = Some(handle.id());
            materials.get_mut(&handle.0).unwrap().weather.y = 3.;
            break;
        }
    }
}

#[derive(Resource)]
struct AirPipeline {
    layout: BindGroupLayoutDescriptor,
    pipeline: CachedRenderPipelineId,
}

fn init(
    mut commands: Commands,
    device: Res<RenderDevice>,
    assets: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "cinematic_air",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                uniform_buffer::<ViewUniform>(true),
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d_multisampled(TextureSampleType::Depth),
            ),
        ),
    );
    let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("cinematic_air".into()),
        layout: vec![
            layout.clone(),
            Surface::bind_group_layout_descriptor(&device),
        ],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: assets.load("embedded://bevy_planet_engine/surface.wesl"),
            shader_defs: vec![
                "AIR_PASS".into(),
                bevy::shader::ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 1),
            ],
            targets: vec![Some(TextureFormat::Rgba16Float.into())],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(AirPipeline { layout, pipeline });
}

#[allow(clippy::too_many_arguments)]
fn resolve(
    view: ViewQuery<(&ViewTarget, &ViewUniformOffset, &ViewDepthStencilTexture)>,
    air: Res<Air>,
    pipeline: Res<AirPipeline>,
    cache: Res<PipelineCache>,
    uniforms: Res<ViewUniforms>,
    materials: Res<ErasedRenderAssets<PreparedMaterial>>,
    groups: Res<MaterialBindGroupAllocators>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let Some(render) = cache.get_render_pipeline(pipeline.pipeline) else {
        return;
    };
    air.ready.store(true, Ordering::Relaxed);
    let Some(id) = air.surface.map(|id| id.untyped()) else {
        return;
    };
    let Some(uniform) = uniforms.uniforms.binding() else {
        return;
    };
    let Some(material) = materials.get(id) else {
        return;
    };
    // Reuse the exact Bevy material bindings for this frame, including
    // the current light, pressure systems, relief map and noise volume.
    let Some(group) = groups
        .get(&id.type_id())
        .and_then(|a| a.get(material.binding.group))
        .and_then(|s| s.bind_group())
    else {
        return;
    };
    let (target, offset, depth) = view.into_inner();
    let post = target.post_process_write();
    let inputs = device.create_bind_group(
        "air_inputs",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((
            uniform,
            post.source,
            &depth.attachment.texture.default_view,
        )),
    );
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("cinematic_air"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: post.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            ..default()
        });
    pass.set_pipeline(render);
    pass.set_bind_group(0, &inputs, &[offset.offset]);
    pass.set_bind_group(1, group, &[]);
    pass.draw(0..3, 0..1);
}
