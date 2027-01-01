//! Measure actual frame intervals through a complete repeatable order.
use super::*;
use std::time::Instant;

#[derive(Default)]
struct Run {
    warm: usize,
    last: Option<Instant>,
    times: Vec<f32>,
}
pub(super) fn install(app: &mut App) {
    if std::env::var_os("BPE_CONVOY_BENCH").is_some() {
        assert!(app.world().resource::<Playback>().capture.is_none());
        app.add_systems(PreUpdate, measure.after(super::super::common::tick));
    }
}
fn measure(
    mut run: Local<Run>,
    mut play: ResMut<Playback>,
    mission: Single<(&Mission, &Deformation)>,
    terrain: Query<&TerrainLod>,
    rivers: Query<&bevy_planet_engine::Rivers>,
    view: Single<&Camera, With<Camera3d>>,
    mut exit: MessageWriter<AppExit>,
) {
    play.paused = true;
    play.time = 0.;
    if run.warm < 45 {
        if !terrain.is_empty()
            && !terrain.iter().any(TerrainLod::pending)
            && !rivers.iter().any(bevy_planet_engine::Rivers::pending)
        {
            run.warm += 1;
        }
        return;
    }
    let now = Instant::now();
    if let Some(prev) = run.last.replace(now) {
        run.times
            .push(now.duration_since(prev).as_secs_f32() * 1000.);
    }
    // Advance four fixed simulation ticks per measured frame.
    play.time = (run.times.len() + 1) as f32 / 15.;
    if run.times.len() == 450 {
        let (m, layer) = *mission;
        assert!(!m.stopped && m.course.at(0.).distance(GOAL) < 0.01 && layer.impacts().len() == 1);
        let worst = run
            .times
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        let strike = run.times[((FIRE + FLIGHT - 1) / 4) as usize];
        run.times.sort_by(f32::total_cmp);
        println!(
            "Convoy {:?}, 450 intervals in ms, median {:.2}, p95 {:.2}, p99 {:.2}, max {:.2} at {:.2}s, strike {:.2}, over 33ms {}",
            view.physical_viewport_size(),
            run.times[224],
            run.times[427],
            run.times[445],
            run.times[449],
            worst as f32 / 15.,
            strike,
            run.times.iter().filter(|&&v| v > 33.).count()
        );
        exit.write(AppExit::Success);
    }
}
