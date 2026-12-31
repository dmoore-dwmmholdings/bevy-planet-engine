//! Windowed playback timings. Exercise the actual camera, atmosphere, bloom
//! and deformation systems with a repeatable 60 Hz segment of each shot.
use super::{Playback, SECONDS, SHOTS, common};
use bevy::{
    camera::RenderTarget,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        render_resource::PollType,
        renderer::RenderDevice,
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
};
use std::time::Instant;

pub fn install(app: &mut App) {
    if let Ok(value) = std::env::var("BPE_TOUR_BENCH") {
        assert!(
            app.world().resource::<Playback>().capture.is_none(),
            "Run capture separately from the benchmark"
        );
        let frames: usize = value.parse().expect("BPE_TOUR_BENCH must be a frame count");
        assert!((10..=300).contains(&frames));
        // Stop a hidden window from racing ahead of GPU work. This
        // conservative synchronization is only enabled for measurements.
        app.sub_app_mut(RenderApp)
            .add_systems(Render, finish_frame.after(RenderSystems::Render));
        app.insert_resource(Bench {
            frames,
            shot: 0,
            step: 0,
            intervals: Vec::with_capacity(frames),
            last: None,
        })
        .add_systems(PreUpdate, measure.after(common::tick));
    }
}

fn finish_frame(device: Res<RenderDevice>) {
    device
        .poll(PollType::wait_indefinitely())
        .expect("GPU completion");
}

#[derive(Resource)]
struct Bench {
    frames: usize,
    shot: u32,
    step: usize,
    intervals: Vec<f64>,
    last: Option<Instant>,
}

fn measure(
    mut bench: ResMut<Bench>,
    mut play: ResMut<Playback>,
    mut commands: Commands,
    target: Single<&RenderTarget, With<Camera3d>>,
) {
    const WARM: usize = 18;
    let b = &mut *bench;
    if b.intervals.len() == b.frames {
        return;
    }
    play.paused = true;
    let now = Instant::now();
    if let Some(last) = b.last.replace(now)
        && b.step > WARM
    {
        b.intervals.push((now - last).as_secs_f64() * 1000.);
    }
    if b.intervals.len() == b.frames {
        commands
            .spawn(Screenshot((*target).clone()))
            .observe(report);
        return;
    }
    play.time = b.shot as f32 * SECONDS + 4. + b.step as f32 / 60.;
    b.step += 1;
}

// Read back only after the timed segment. A skipped or empty pass must
// never count as a successful benchmark.
fn report(
    shot: On<ScreenshotCaptured>,
    window: Single<&Window>,
    mut bench: ResMut<Bench>,
    mut exit: MessageWriter<AppExit>,
) {
    let b = &mut *bench;
    let (lo, hi) = shot
        .image
        .data
        .as_ref()
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .step_by(127)
        .map(|px| px[1])
        .fold((255u8, 0u8), |(lo, hi), g| (lo.min(g), hi.max(g)));
    assert!(hi - lo >= 12, "No rendered scene for shot {}", b.shot + 1);
    b.intervals.sort_by(f64::total_cmp);
    let total: f64 = b.intervals.iter().sum();
    println!(
        "shot {:02} window {} scene {} fps {:.1} p50 {:.2} p95 {:.2} max {:.2} ms >33ms {}/{}",
        b.shot + 1,
        window.physical_size(),
        shot.image.size(),
        1000. * b.frames as f64 / total,
        b.intervals[b.frames / 2],
        b.intervals[(95 * b.frames).div_ceil(100) - 1],
        b.intervals[b.frames - 1],
        b.intervals.iter().filter(|&&ms| ms > 33.33).count(),
        b.frames
    );
    b.shot += 1;
    if b.shot == SHOTS {
        exit.write(AppExit::Success);
        return;
    }
    b.intervals.clear();
    b.step = 0;
    b.last = None;
}
