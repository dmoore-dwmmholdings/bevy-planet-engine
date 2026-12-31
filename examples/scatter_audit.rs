//! Headless host/peer simulation using the same rules as the rendered example.
//! Run with --release --example scatter_audit to measure the fixed workload.
#[path = "scattering/recipes.rs"]
mod recipes;
use bevy::prelude::*;
use bevy_planet_engine::{prelude::*, scatter::*};
use recipes::*;
use std::{hint::black_box, time::Instant};

fn main() {
    for body in [Body::Planet, Body::Moon] {
        audit(body);
    }
}

fn audit(body: Body) {
    let start = Instant::now();
    let mut world = Preset::Temperate.world(42);
    world.profile.roughness = 0.15;
    let sampler = world.sampler(body);
    let center = focus(&sampler, body);
    let recipe = PopulationRecipe::new(
        &world,
        body,
        u32::from(body == Body::Moon),
        100.,
        layers(body),
        2,
    );
    let mut host = Population::new(recipe.clone());
    let cells = host.required_cells(center, 0.028);
    let init = start.elapsed();
    let batch = |cells: &[Cell]| recipe.batch(cells, |c| evaluate(&sampler, c), |_, _| {});
    let start = Instant::now();
    host.install(batch(&cells)).unwrap();
    let generation = start.elapsed();
    let mut peer = Population::new(recipe.clone());
    let victim = host
        .blockers(center, 0.028)
        .map(|(c, _)| c)
        .find(|c| c.id.layer == TREE);
    assert_eq!(victim.is_some(), body == Body::Planet);
    if let Some(c) = victim {
        assert!(host.remove(c.id));
        assert!(peer.apply_removal(recipe.fingerprint(), c.id).unwrap());
    }
    for &cell in cells.iter().rev() {
        peer.install(batch(&[cell])).unwrap();
        assert_eq!(host.cell_checksum(cell), peer.cell_checksum(cell));
    }
    let query = |p: &Population| p.blockers(center, 0.028).collect::<Vec<_>>();
    let blockers = query(&host);
    assert_eq!(blockers, query(&peer));
    assert!(
        blockers
            .iter()
            .all(|(c, _)| c.id.layer != BRUSH && Some(*c) != victim)
    );
    assert!(!blockers.is_empty());
    let start = Instant::now();
    for _ in 0..10000 {
        black_box(host.blockers(black_box(center), 0.003).count());
    }
    println!(
        "{body:?}: init {init:?}, {} cells, {} records in {generation:?}, {} blockers after replay, mean query {:?}",
        cells.len(),
        host.generated().count(),
        blockers.len(),
        start.elapsed() / 10000
    );
}

#[test]
fn replay_matches_across_job_orders() {
    main();
}
