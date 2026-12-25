//! The animated four-pane race: rounds, timing and input. Drawing is in
//! [`crate::render`].

use crate::grid::{Cell, Grid};
use crate::mapgen::{generate, pick_in, MapKind};
use crate::planner::{Planner, Search, Status};
use crate::render::*;
use crate::rng::Rng;

pub use crate::render::{HEIGHT, WIDTH};

/// Ticks for the pulse to travel from start to goal.
const REVEAL_TICKS: u32 = 48;
/// Ticks the runner covers after the last pane has finished.
const HOLD_TICKS: u32 = 150;
/// Length of the cross-fade between rounds, and after a click.
const FADE_TICKS: u32 = 45;
const CLICK_FADE_TICKS: u32 = 18;
const ROUNDS_PER_MAP: u32 = 2;
/// Runner speed in cells per tick, the same in every pane.
const RUNNER_SPEED: f32 = 1.5;

/// Colour of cells that are on the open list.
const EDGE: Rgb = [30.0, 112.0, 130.0];
/// Cells of travel between contour lines, and the light they add.
const CONTOUR: f32 = 10.0;
const CONTOUR_GLOW: Rgb = [9.0, 44.0, 56.0];

/// Cells every pane expands on a given tick. The rate climbs steadily, which
/// makes a flood's radius (rather than its area) grow at an even pace. It
/// depends only on time, so no planner gets an advantage.
fn rate(tick: u32) -> usize {
    (3 + tick / 8).min(36) as usize
}

struct Pane {
    search: Search,
    trace: Option<Trace>,
    /// Ticks since the search ended.
    since_done: u32,
    /// Smoothed floor colour and emitted light per cell.
    floor: Field,
    light: Field,
}

pub struct Demo {
    rng: Rng,
    grid: Grid,
    backdrop: Backdrop,
    palette: Palette,
    bloom: Bloom,
    kind: usize,
    rounds_left: u32,
    /// Cells that the start can reach.
    region: Vec<Cell>,
    start: Cell,
    goal: Cell,
    panes: Vec<Pane>,
    /// First pane to reach the goal, and when.
    leader: Option<(usize, u32)>,
    ticks: u32,
    /// Tick at which the n-th expansion happened. Shared by all panes, because
    /// they expand in step.
    born: Vec<f32>,
    hold: u32,
    fade: (u32, u32),
    /// Goal cell of the press in progress, so holding still does not restart.
    pressed: Option<Cell>,
    frame: Vec<u32>,
    old_frame: Vec<u32>,
}

impl Demo {
    pub fn new(seed: u32) -> Self {
        let grid = Grid::new(COLS, ROWS);
        let mut demo = Demo {
            rng: Rng::new(0),
            backdrop: Backdrop::new(&grid),
            grid,
            palette: Palette::new(),
            bloom: Bloom::new(),
            kind: 0,
            rounds_left: 0,
            region: Vec::new(),
            start: Cell::new(1, 1),
            goal: Cell::new(1, 1),
            panes: Vec::new(),
            leader: None,
            ticks: 0,
            born: Vec::new(),
            hold: 0,
            fade: (0, 1),
            pressed: None,
            frame: vec![BACKGROUND; WIDTH * HEIGHT],
            old_frame: vec![BACKGROUND; WIDTH * HEIGHT],
        };
        demo.reset(seed);
        demo
    }

    /// Starts over from a seed, fading in from the background colour. The
    /// framebuffer stays where it is in memory.
    pub fn reset(&mut self, seed: u32) {
        self.rng = Rng::new(u64::from(seed));
        self.kind = self.rng.below(MapKind::ALL.len());
        self.pressed = None;
        self.frame.fill(BACKGROUND);
        self.new_map();
    }

    /// Moves on to the next kind of map with fresh contents.
    pub fn new_map(&mut self) {
        self.kind = (self.kind + 1) % MapKind::ALL.len();
        let seed = u64::from(self.rng.next_u32());
        self.grid = generate(MapKind::ALL[self.kind], COLS, ROWS, seed);
        self.backdrop = Backdrop::new(&self.grid);
        self.region = self.grid.largest_region();
        self.rounds_left = ROUNDS_PER_MAP;
        self.new_endpoints();
    }

    fn new_endpoints(&mut self) {
        self.rounds_left = self.rounds_left.saturating_sub(1);
        let mut visible = self.region.clone();
        visible.retain(|c| !under_label(*c));
        // Of a few random pairs, take the one with the biggest detour. Routes
        // that are nearly straight make a dull race.
        let mut most = 0.0;
        for _ in 0..8 {
            let Some((start, goal)) = pick_in(&visible, &self.grid, &mut self.rng) else {
                break;
            };
            let mut search = Search::new(Planner::AStar, &self.grid, start, goal);
            search.run(&self.grid);
            let length = search.path_length(&self.grid).unwrap_or(0.0);
            let detour = length / start.dist(goal).max(1.0);
            if detour > most {
                most = detour;
                self.start = start;
                self.goal = goal;
            }
        }
        self.restart(FADE_TICKS);
    }

    fn restart(&mut self, fade: u32) {
        self.panes = Planner::ALL
            .iter()
            .map(|p| Pane {
                search: Search::new(*p, &self.grid, self.start, self.goal),
                trace: None,
                since_done: 0,
                floor: new_field(),
                light: new_field(),
            })
            .collect();
        self.leader = None;
        self.ticks = 0;
        self.born.clear();
        self.born.push(0.0);
        self.hold = 0;
        self.fade = (fade, fade);
        self.old_frame.copy_from_slice(&self.frame);
    }

    /// Advances one frame and redraws.
    pub fn tick(&mut self) {
        if self.hold > HOLD_TICKS {
            if self.rounds_left == 0 {
                self.new_map();
            } else {
                self.new_endpoints();
            }
        }
        self.advance();
        self.render();
    }

    fn advance(&mut self) {
        let budget = rate(self.ticks);
        for i in 1..=budget {
            self.born.push(self.ticks as f32 + i as f32 / budget as f32);
        }
        self.ticks += 1;
        let mut all_drawn = true;
        for pane in &mut self.panes {
            if pane.search.status() != Status::Running {
                pane.since_done += 1;
            } else if pane.search.step(&self.grid, budget) == Status::Found {
                pane.trace = pane
                    .search
                    .path(&self.grid)
                    .map(|p| Trace::new(&corners(&p)));
            }
            all_drawn &= pane.since_done >= REVEAL_TICKS;
        }
        if self.leader.is_none() {
            // On the same tick, fewer expansions got there first.
            self.leader = (0..self.panes.len())
                .filter(|i| self.panes[*i].search.status() == Status::Found)
                .min_by_key(|i| self.panes[*i].search.expanded())
                .map(|i| (i, self.ticks));
        }
        if all_drawn {
            self.hold += 1;
        }
    }

    /// Pressing or dragging inside any pane moves the goal to that cell, or to
    /// the nearest cell the start can reach.
    pub fn pointer(&mut self, x: i32, y: i32, down: bool) {
        if !down {
            self.pressed = None;
            return;
        }
        let Some(cell) = cell_at(x, y) else { return };
        if self.pressed == Some(cell) {
            return;
        }
        self.pressed = Some(cell);
        let nearest = self
            .region
            .iter()
            .filter(|c| **c != self.start)
            .min_by(|a, b| a.dist(cell).total_cmp(&b.dist(cell)));
        if let Some(goal) = nearest.copied() {
            self.goal = goal;
            self.restart(CLICK_FADE_TICKS);
        }
    }

    /// Pixels in RGBA byte order.
    pub fn frame(&self) -> &[u32] {
        &self.frame
    }

    /// 0..=3: cells expanded per pane. 4..=7: path length per pane in cells,
    /// 0 until found. Anything else: 0.
    pub fn stat(&self, id: u32) -> f32 {
        let pane = self.panes.get(id as usize % 4);
        match (pane, id) {
            (Some(p), 0..=3) => p.search.expanded() as f32,
            (Some(p), 4..=7) => p.search.path_length(&self.grid).unwrap_or(0.0) as f32,
            _ => 0.0,
        }
    }

    pub fn goal(&self) -> Cell {
        self.goal
    }

    pub fn start(&self) -> Cell {
        self.start
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    fn render(&mut self) {
        let now = self.ticks as f32;
        let goal_cell = self.goal.y as usize * COLS + self.goal.x as usize;
        let (start, goal) = (center(self.start), center(self.goal));
        // Slow triangle wave, smoothed: one beat every 1.5 seconds.
        let beat = |offset: u32| {
            let t = ((self.ticks + offset) % 90) as f32 / 90.0;
            smooth(0.0, 1.0, 1.0 - (2.0 * t - 1.0).abs())
        };

        for (i, pane) in self.panes.iter_mut().enumerate() {
            let done = pane.since_done as f32;
            // Once the path is known, dim the search so the path stands out.
            let settle = smooth(0.0, 70.0, done);
            let dim = 1.0 - 0.42 * settle;
            pane.search.each_cell(|c, order, cost| {
                let (floor, light) = match order {
                    // Reached but not expanded: a steady outline.
                    0 => (EDGE.map(|v| v * (1.0 - 0.45 * settle)), [5.0, 22.0, 26.0]),
                    n => {
                        let (floor, light) = self.palette.explored(now - self.born[n as usize]);
                        // Contour lines of equal distance from the start.
                        let phase = (cost as f32 / CONTOUR).fract() * CONTOUR;
                        let line = (1.0 - (phase - 1.2).abs() / 1.2).max(0.0);
                        ([0, 1, 2].map(|i| floor[i] + CONTOUR_GLOW[i] * line), light)
                    }
                };
                // Ease towards the target, so cells never pop.
                pane.floor[c] = mix(pane.floor[c], floor.map(|v| v * dim), 0.3);
                pane.light[c] = mix(pane.light[c], light.map(|v| v * dim), 0.3);
            });
            self.backdrop.pad_walls(&mut pane.floor);

            let mut light = pane.light.clone();
            let mut beam = None;
            if let Some(trace) = &pane.trace {
                let t = done / REVEAL_TICKS as f32;
                let gone = done - REVEAL_TICKS as f32 - 6.0;
                let lap = trace.length + RUNNER_TAIL + 12.0;
                let b = Beam {
                    head: (trace.length + 1.0) * smooth(0.0, 1.0, t),
                    pulse: 1.0 - smooth(1.0, 1.6, t),
                    runner: (gone > 0.0).then(|| gone * RUNNER_SPEED % lap),
                };
                b.shine(trace, &mut light);
                beam = Some((trace, b));
            }
            let warm = 1.6 + 2.0 * beat(0);
            light[goal_cell] = mix(light[goal_cell], ACCENT.map(|c| c * warm), 0.8);
            self.bloom.spread(&mut light);

            let mut view = PaneView::new(&mut self.frame, i);
            view.compose(&self.backdrop, &pane.floor, &light, &self.palette);

            if let Some((trace, beam)) = beam {
                view.trace(trace, beam);
                if beam.pulse > 0.0 && beam.head < trace.length {
                    let at = trace.position(beam.head);
                    view.blob(at, 16.0, HOT, 0.7);
                }
                if let Some(run) = beam.runner {
                    // Fade out just past the goal, and in at the start.
                    let shown = smooth(0.0, 5.0, run)
                        * (1.0 - smooth(trace.length, trace.length + 4.0, run));
                    let at = trace.position(run);
                    view.blob(at, 18.0, ACCENT, 0.8 * shown);
                    view.disc(at, 4.0, [255.0, 246.0, 236.0], shown);
                }
                // Two ripples when the pulse arrives.
                for delay in [0.0, 14.0] {
                    let t = (done - REVEAL_TICKS as f32 * 0.9 - delay) / 55.0;
                    if (0.0..1.0).contains(&t) {
                        let fade = (1.0 - t) * (1.0 - t);
                        view.ring(goal, 6.0 + 46.0 * t.sqrt(), 1.4, ACCENT, 0.9 * fade);
                    }
                }
            }

            // Goal: a dot inside a ring that slowly breathes, plus a faint
            // ring that drifts outward.
            let drift = (self.ticks % 90) as f32 / 90.0;
            view.ring(goal, 7.0 + 13.0 * drift, 0.8, ACCENT, 0.55 * (1.0 - drift));
            view.disc(goal, 8.4, [16.0, 12.0, 12.0], 0.75);
            view.ring(goal, 6.2 + beat(0), 1.0, ACCENT, 1.0);
            view.disc(goal, 2.8, mix(ACCENT, HOT, 0.5 * beat(0)), 1.0);
            view.blob(start, 14.0, LIGHT, 0.3);
            view.disc(start, 5.4, [10.0, 13.0, 16.0], 0.85);
            view.disc(start, 3.7, LIGHT, 1.0);

            if let Some((leader, at)) = self.leader {
                if leader == i {
                    let t = now - at as f32;
                    let s = smooth(0.0, 24.0, t) * (1.0 - smooth(50.0, 150.0, t));
                    view.border(ACCENT, s);
                }
            }
        }

        let (left, total) = self.fade;
        if left > 0 {
            let keep = 256.0 * smooth(0.0, 1.0, left as f32 / total as f32);
            cross_fade(&mut self.frame, &self.old_frame, keep as u32);
            self.fade.0 -= 1;
        }
    }
}

/// Drops the points in the middle of straight runs.
fn corners(path: &[Cell]) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    for c in path {
        if let [.., a, b] = out[..] {
            if (b.x - a.x) * (c.y - b.y) == (b.y - a.y) * (c.x - b.x) {
                out.pop();
            }
        }
        out.push(*c);
    }
    out
}
