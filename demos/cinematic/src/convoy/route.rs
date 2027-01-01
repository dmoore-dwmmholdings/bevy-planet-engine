//! Local orders on the collision grid. Coordinates are in grid cells.
//! Keep the game-specific ford limits and formation policy in the demo.
use bevy::prelude::*;
use bevy_planet_engine::CollisionTile;
use std::{cmp::Reverse, collections::BinaryHeap};

pub const HALF: i32 = 80;
pub const CELL: f32 = 0.0001;
const SIDE: usize = (HALF * 2 + 1) as usize;
fn index(p: IVec2) -> usize {
    (p.y + HALF) as usize * SIDE + (p.x + HALF) as usize
}

// Small fixed stands for this scenario. The same candidates drive movement
// and display. A flooded stand loses its visible and blocking trees.
pub fn trees(tile: &CollisionTile) -> impl Iterator<Item = (Vec2, f32)> + '_ {
    let stands = [
        (-65., 8.),
        (-44., -23.),
        (-28., 13.),
        (-17., -4.),
        (-8., 21.),
        (7., -15.),
        (13., 25.),
        (24., -19.),
        (39., 31.),
        (54., -12.),
        (70., 27.),
        (71., -5.),
    ];
    stands.into_iter().enumerate().flat_map(move |(i, (x, y))| {
        (0..if i == 3 { 6 } else { 19 }).filter_map(move |k| {
            let angle = k as f32 * 2.39996 + i as f32;
            let p = (Vec2::new(x, y) + Vec2::from_angle(angle) * (k as f32).sqrt() * 2.25).round();
            let sample = tile.sites()[index(p.as_ivec2())];
            (sample.depth == 0.).then_some((p, 0.76 + 0.32 * (angle * 23.).sin()))
        })
    })
}

pub struct Grid {
    open: Vec<bool>,
}

impl Grid {
    pub fn new(tile: &CollisionTile) -> Self {
        let mut open = vec![false; SIDE * SIDE];
        let sites = tile.sites();
        let mut blocked = vec![false; sites.len()];
        for y in 1..SIDE - 1 {
            for x in 1..SIDE - 1 {
                let i = y * SIDE + x;
                let s = sites[i];
                // Only cross within the surveyed ford. A crater can close it.
                blocked[i] = s.depth > 0.00007
                    || (s.depth > 0. && y.abs_diff(HALF as usize) > 6)
                    || [i - 1, i + 1, i - SIDE, i + SIDE]
                        .iter()
                        .any(|&j| (s.elevation - sites[j].elevation).abs() > CELL * 0.56);
            }
        }
        for (p, _) in trees(tile) {
            blocked[index(p.as_ivec2())] = true;
        }
        // Inflate obstacles by the chassis half-width and steering margin.
        for y in 3..SIDE - 3 {
            for x in 3..SIDE - 3 {
                open[y * SIDE + x] = (y - 2..=y + 2)
                    .all(|v| !blocked[v * SIDE + x - 2..=v * SIDE + x + 2].contains(&true));
            }
        }
        Self { open }
    }
    fn free(&self, p: IVec2) -> bool {
        p.abs().max_element() < HALF && self.open[index(p)]
    }
    pub fn clear(&self, a: Vec2, b: Vec2) -> bool {
        let n = (4. * a.distance(b)).ceil().max(1.) as usize;
        let mut prev = a.round().as_ivec2();
        (0..=n).all(|i| {
            let p = a.lerp(b, i as f32 / n as f32).round().as_ivec2();
            let ok = self.free(p)
                && self.free(IVec2::new(p.x, prev.y))
                && self.free(IVec2::new(prev.x, p.y));
            prev = p;
            ok
        })
    }

    /// Octile A* with stable ties, followed by checked straight-line shortcuts.
    pub fn plan(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
        let start = from.round().as_ivec2();
        let end = to.round().as_ivec2();
        if !self.free(start) || !self.free(end) {
            return None;
        }
        let h = |p: IVec2| {
            let d = (p - end).abs();
            10 * d.max_element() + 4 * d.min_element()
        };
        let mut cost = vec![i32::MAX; self.open.len()];
        let mut prev = vec![start; self.open.len()];
        let mut queue = BinaryHeap::new();
        cost[index(start)] = 0;
        queue.push(Reverse((h(start), 0, start.to_array())));
        while let Some(Reverse((_, g, xy))) = queue.pop() {
            let p = IVec2::from_array(xy);
            if g != cost[index(p)] {
                continue;
            }
            if p == end {
                let mut path = vec![to];
                let mut q = p;
                while q != start {
                    q = prev[index(q)];
                    if q != start {
                        path.push(q.as_vec2());
                    }
                }
                let mut out = vec![from];
                let mut a = from;
                while !path.is_empty() {
                    let i = path.iter().position(|&b| self.clear(a, b))?;
                    a = path[i];
                    out.push(a);
                    path.truncate(i);
                }
                return Some(out);
            }
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let q = p + IVec2::new(dx, dy);
                    if !self.free(q)
                        || !self.free(IVec2::new(q.x, p.y))
                        || !self.free(IVec2::new(p.x, q.y))
                    {
                        continue;
                    }
                    let next = g + if dx * dy == 0 { 10 } else { 14 };
                    let id = index(q);
                    if cost[id] > next {
                        cost[id] = next;
                        prev[id] = p;
                        queue.push(Reverse((next + h(q), next, q.to_array())));
                    }
                }
            }
        }
        None
    }
}

pub struct Course {
    pub path: Vec<Vec2>,
    pub head: f32,
    pub end: f32,
}
impl Course {
    pub fn new(path: Vec<Vec2>, head: f32) -> Self {
        let end = path.windows(2).map(|s| s[0].distance(s[1])).sum();
        Self { path, head, end }
    }
    pub fn at(&self, offset: f32) -> Vec2 {
        let mut d = (self.head + offset).max(0.);
        for s in self.path.windows(2) {
            let len = s[0].distance(s[1]);
            if len > d {
                return s[0].lerp(s[1], d / len);
            }
            d -= len;
        }
        *self.path.last().unwrap()
    }
    pub fn redirect(&mut self, grid: &Grid, goal: Vec2, tail: f32) -> bool {
        let Some(order) = grid.plan(self.at(0.), goal) else {
            return false;
        };
        // Retain the actual trail under the following vehicles at a turn.
        let mut path = vec![self.at(-tail)];
        let mut d = 0.;
        for pair in self.path.windows(2) {
            d += pair[0].distance(pair[1]);
            if d > self.head - tail && d < self.head {
                path.push(pair[1]);
            }
        }
        path.extend(order);
        if !path.windows(2).all(|s| grid.clear(s[0], s[1])) {
            return false;
        }
        *self = Self::new(path, tail);
        true
    }
}
