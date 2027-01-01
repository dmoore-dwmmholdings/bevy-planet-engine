//! One live scenario. An order crosses a surveyed ford, artillery changes
//! the route, and a rain front wears away the tracks. A blocked order holds
//! the column until the next valid destination. R restarts the simulation.
mod bench;
mod route;
mod scene;
use super::{common::Playback, crossing};
use bevy::prelude::*;
use bevy_planet_engine::prelude::*;
use route::*;
pub(super) use scene::run;

const COUNT: usize = 4;
const GAP: f32 = 10.;
const TAIL: f32 = GAP * (COUNT - 1) as f32;
const UNIT: f32 = CELL * 0.66;
const GAUGE: f32 = UNIT * 1.82;
const START: Vec2 = Vec2::new(-34., -8.);
const GOAL: Vec2 = Vec2::new(67., 10.);
const STEP: f32 = 1. / 60.;
const FIRE: u32 = 690;
const FLIGHT: u32 = 48;

fn world() -> PlanetWorld {
    let mut w = Preset::Temperate.world(42);
    w.profile.relief = 0.46;
    w.profile.roughness = 0.3;
    w.sea_level = -0.004;
    w
}
#[derive(Component)]
struct Mission {
    base: SurfaceSampler,
    frame: Quat,
    tile: CollisionTile,
    grid: Grid,
    course: Course,
    goal: Vec2,
    tick: u32,
    stopped: bool,
    manual: bool,
    shot: Option<(u32, Vec2, Vec3)>,
    belts: [Tread; 2 * COUNT],
    notice: Option<(u32, &'static str)>,
    view: usize,
}
impl Mission {
    fn new(layer: &Deformation) -> Self {
        let base = world().sampler(Body::Planet);
        let section = base.river_path(2081).nth(3).unwrap();
        let ford = base.crossing(section.direction).unwrap();
        assert!(ford.ford(7., 0.56, 2.));
        let z = *section.direction;
        let y = z.cross(*ford.banks[1] - *ford.banks[0]).normalize();
        let frame = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z)).normalize();
        let tile = CollisionTile::new(
            layer.surface(&base),
            frame,
            CELL * HALF as f32,
            (2 * HALF) as u16,
        )
        .unwrap();
        let grid = Grid::new(&tile);
        let course = Self::initial(&grid);
        Self {
            base,
            frame,
            tile,
            grid,
            course,
            goal: GOAL,
            tick: 0,
            stopped: false,
            manual: false,
            shot: None,
            belts: [Tread::default(); 2 * COUNT],
            notice: None,
            view: 0,
        }
    }
    fn initial(grid: &Grid) -> Course {
        let mut path = vec![START - TAIL * Vec2::X];
        assert!(grid.clear(path[0], START));
        path.extend(
            grid.plan(START, GOAL)
                .expect("seeded crossing must be open"),
        );
        Course::new(path, TAIL)
    }
    fn reset(&mut self, layer: &mut Deformation) {
        *layer = Deformation::default();
        self.tile.refresh(layer.surface(&self.base)).unwrap();
        self.grid = Grid::new(&self.tile);
        self.course = Self::initial(&self.grid);
        self.goal = GOAL;
        self.tick = 0;
        self.stopped = false;
        self.manual = false;
        self.shot = None;
        self.notice = None;
        self.belts.fill(Tread::default());
    }
    fn dir(&self, p: Vec2) -> Dir3 {
        Dir3::new(self.frame * (p * CELL).extend(1.)).unwrap()
    }
    fn grid_pos(&self, point: Vec3) -> Vec2 {
        let v = self.frame.inverse() * point;
        v.truncate() / (v.z * CELL)
    }
    fn point(&self, layer: &Deformation, p: Vec2) -> Vec3 {
        let d = self.dir(p);
        *d * (1. + layer.surface(&self.base).site(d).elevation)
    }
    fn order(&mut self, p: Vec2) {
        if self.course.redirect(&self.grid, p, TAIL) {
            self.manual = true;
            self.goal = p;
            self.stopped = false;
            self.notice = Some((self.tick + 120, "New destination"));
        } else {
            self.notice = Some((self.tick + 150, "No safe route · order unchanged"));
        }
    }
    fn fire(&mut self, p: Vec2, manual: bool) {
        // Refuse fire inside the moving formation, including the ground
        // it can cover before the shell arrives.
        if (0..=TAIL as i32 + 4).any(|i| self.course.at(i as f32 - TAIL).distance(p) < 15.) {
            self.notice = Some((self.tick + 120, "Too close to convoy"));
            return;
        }
        if self.shot.is_some_and(|(t, _, _)| t + 60 > self.tick) {
            self.notice = Some((self.tick + 60, "Reloading"));
            return;
        }
        let z = *self.dir(p);
        let ray = Ray3d::new(z * 1.1, Dir3::new(-z).unwrap());
        if let Some(hit) = self.tile.raycast(ray, 0.2) {
            self.manual |= manual;
            self.shot = Some((self.tick + FLIGHT, p, hit.point));
        } else {
            self.notice = Some((self.tick + 120, "Outside survey area"));
        }
    }
    fn rain(&self) -> f32 {
        let t = self.tick as f32 * STEP;
        ((t - 13.) * 0.55).clamp(0., 1.) * ((26. - t) * 0.6).clamp(0., 1.)
    }
    fn advance(&mut self, layer: &mut Deformation) {
        self.tick += 1;
        if self.tick == FIRE && !self.manual {
            self.fire(self.course.at(23.), false);
        }
        if let Some((t, _, point)) = self.shot
            && t == self.tick
        {
            let impact = Impact {
                center: Dir3::new(point).unwrap(),
                radius: 8. * CELL,
                depth: 3.65 * CELL,
            };
            if layer.impact(impact) {
                if self.tile.refresh(layer.surface(&self.base)).unwrap() > 0 {
                    self.grid = Grid::new(&self.tile);
                    self.stopped = !self.course.redirect(&self.grid, self.goal, TAIL);
                    self.notice = Some((
                        t + 240,
                        if self.stopped {
                            "Route blocked"
                        } else {
                            "Route recalculated"
                        },
                    ));
                }
            } else {
                self.notice = Some((t + 75, "Impact limit reached"));
            }
        }
        if !self.stopped {
            self.course.head = (self.course.head + 4.5 * STEP).min(self.course.end);
        }
        if self.tick % 3 == 1 {
            for i in 0..COUNT {
                let offset = -(i as f32) * GAP;
                let center = self.course.at(offset);
                let dir = self.heading(offset);
                for side in 0..2 {
                    let p = center + dir.perp() * ((side as f32 * 2. - 1.) * GAUGE / CELL);
                    let d = self.dir(p);
                    let belt = &mut self.belts[2 * i + side];
                    if layer.site(&self.base, d).depth > 0. {
                        belt.lift();
                    } else {
                        belt.touch(layer, d, UNIT * 1.04);
                    }
                }
            }
        }
        if self.tick.is_multiple_of(6) {
            layer.weather(6. * STEP, |_| self.rain());
        }
    }
    // Bilinear bed samples for the soft contact shadow. Vehicle support
    // itself uses the live sampler at all six suspension points.
    fn shadow_height(&self, p: Vec3) -> f32 {
        let v = (self.grid_pos(p) + Vec2::splat(HALF as f32))
            .clamp(Vec2::ZERO, Vec2::splat((HALF * 2) as f32 - 0.001));
        let f = v.fract();
        let n = self.tile.cells() + 1;
        let i = v.y as usize * n + v.x as usize;
        let a = self.tile.sites();
        let row = |i: usize| a[i].elevation.lerp(a[i + 1].elevation, f.x);
        row(i).lerp(row(i + n), f.y)
    }
    fn heading(&self, d: f32) -> Vec2 {
        (self.course.at(d + 2.4) - self.course.at(d - 2.4))
            .try_normalize()
            .unwrap_or(Vec2::X)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn column_crosses_replans_and_arrives() {
        let mut layer = Deformation::default();
        let mut m = Mission::new(&layer);
        let mut wet = false;
        let mut changed = false;
        let mut count = 0;
        for _ in 0..1920 {
            m.advance(&mut layer);
            let pos = m.course.at(0.);
            wet |= layer.site(&m.base, m.dir(pos)).depth > 0.;
            if m.tick == FIRE + FLIGHT {
                changed = m.course.path.len() > 3;
            }
            if let Some((t, p, _)) = m.shot
                && m.tick >= t
            {
                for i in 0..COUNT {
                    assert!(m.course.at(-(i as f32) * GAP).distance(p) > 8.);
                }
            }
            count = count.max(layer.track_count());
        }
        assert!(wet && changed && !m.stopped);
        assert_eq!(layer.impacts().len(), 1);
        assert!(m.course.at(0.).distance(GOAL) < 0.01);
        assert!(layer.track_count() < count);
        m.reset(&mut layer);
        assert!(layer.impacts().is_empty());
        assert_eq!(layer.track_count(), 0);
        m.fire(START, true);
        assert!(m.shot.is_none());
        m.fire(Vec2::ZERO, true);
        for _ in 0..FLIGHT {
            m.advance(&mut layer);
        }
        assert!(m.stopped, "the ford should close after a deep impact");
        let hold = m.course.head;
        for _ in 0..120 {
            m.advance(&mut layer);
        }
        assert_eq!(hold, m.course.head);
        m.order(Vec2::new(200., 0.));
        assert_eq!(m.goal, GOAL);
        m.order(Vec2::new(-10., 0.));
        assert_eq!(m.goal, Vec2::new(-10., 0.));
        assert!(!m.stopped);
    }
}
