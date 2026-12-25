//! The animated four-pane race. Pure Rust: it only writes to a framebuffer.

use crate::grid::{Cell, Grid};
use crate::mapgen::{generate, pick_in, MapKind};
use crate::planner::{Planner, Search, Status};
use crate::rng::Rng;

pub const WIDTH: usize = 480;
pub const HEIGHT: usize = 320;

/// Pixels per map cell.
const CELL: usize = 4;
const COLS: usize = 59;
const ROWS: usize = 39;
const MARGIN: usize = 2;
const GUTTER: usize = 4;

/// Expansions per pane per tick. Equal for all panes, so it is a fair race.
const RATE: u32 = 6;
/// Ticks to draw a finished path.
const REVEAL_TICKS: u32 = 40;
/// Ticks to hold the finished picture (2 s at 60 Hz).
const HOLD_TICKS: u32 = 120;

type Rgb = [f32; 3];
const BACKGROUND: Rgb = [12.0, 15.0, 18.0];
const PANEL: Rgb = [21.0, 23.0, 26.0];
const WALL: Rgb = [90.0, 94.0, 100.0];
const LIGHT: Rgb = [236.0, 232.0, 225.0];
const ACCENT: Rgb = [255.0, 106.0, 61.0];
const CYAN: Rgb = [95.0, 212.0, 224.0];

struct Pane {
    search: Search,
    path: Vec<Cell>,
    length: f32,
    /// Ticks since the search ended.
    since_done: u32,
}

pub struct Demo {
    rng: Rng,
    grid: Grid,
    kind: usize,
    /// Cells that can be used as start or goal.
    region: Vec<Cell>,
    start: Cell,
    goal: Cell,
    panes: Vec<Pane>,
    ticks: u32,
    hold: u32,
    /// Goal cell of the press in progress, so holding still does not restart.
    pressed: Option<Cell>,
    frame: Vec<u8>,
}

impl Demo {
    pub fn new(seed: u32) -> Self {
        let mut demo = Demo {
            rng: Rng::new(0),
            grid: Grid::new(COLS, ROWS),
            kind: 0,
            region: Vec::new(),
            start: Cell::new(1, 1),
            goal: Cell::new(1, 1),
            panes: Vec::new(),
            ticks: 0,
            hold: 0,
            pressed: None,
            frame: vec![255; WIDTH * HEIGHT * 4],
        };
        demo.reset(seed);
        demo
    }

    /// Starts over from a seed. The framebuffer stays where it is in memory.
    pub fn reset(&mut self, seed: u32) {
        self.rng = Rng::new(u64::from(seed));
        self.kind = self.rng.below(MapKind::ALL.len());
        self.pressed = None;
        self.new_map();
    }

    /// Moves on to the next kind of map with fresh contents.
    pub fn new_map(&mut self) {
        self.kind = (self.kind + 1) % MapKind::ALL.len();
        let seed = u64::from(self.rng.next_u32());
        self.grid = generate(MapKind::ALL[self.kind], COLS, ROWS, seed);
        self.region = self.grid.largest_region();
        self.new_endpoints();
    }

    fn new_endpoints(&mut self) {
        if let Some((start, goal)) = pick_in(&self.region, &self.grid, &mut self.rng) {
            self.start = start;
            self.goal = goal;
        }
        self.restart();
    }

    fn restart(&mut self) {
        self.panes = Planner::ALL
            .iter()
            .map(|p| Pane {
                search: Search::new(*p, &self.grid, self.start, self.goal),
                path: Vec::new(),
                length: 0.0,
                since_done: 0,
            })
            .collect();
        self.ticks = 0;
        self.hold = 0;
        self.render();
    }

    /// Advances one frame and redraws.
    pub fn tick(&mut self) {
        self.ticks += 1;
        let mut all_drawn = true;
        for pane in &mut self.panes {
            if pane.search.status() != Status::Running {
                pane.since_done += 1;
            } else if pane.search.step(&self.grid, RATE as usize) == Status::Found {
                pane.path = corners(&pane.search.path(&self.grid).unwrap_or_default());
                pane.length = pane.search.path_length(&self.grid).unwrap_or(0.0) as f32;
            }
            all_drawn &= pane.since_done >= REVEAL_TICKS;
        }
        if all_drawn {
            self.hold += 1;
        }
        if self.hold > HOLD_TICKS {
            self.new_endpoints();
        } else {
            self.render();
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
            self.restart();
        }
    }

    pub fn frame(&self) -> &[u8] {
        &self.frame
    }

    /// 0..=3: cells expanded per pane. 4..=7: path length per pane in cells,
    /// 0 until found. Anything else: 0.
    pub fn stat(&self, id: u32) -> f32 {
        let pane = self.panes.get(id as usize % 4);
        match (pane, id) {
            (Some(p), 0..=3) => p.search.expanded() as f32,
            (Some(p), 4..=7) => p.length,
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
        let mut canvas = Canvas {
            pixels: &mut self.frame,
        };
        canvas.rect(0, 0, WIDTH, HEIGHT, BACKGROUND);
        for (i, pane) in self.panes.iter().enumerate() {
            let (ox, oy) = pane_origin(i);
            // Once the path is known, dim the search so the path stands out.
            let settle = (pane.since_done as f32 / REVEAL_TICKS as f32).min(1.0);
            let strength = 1.0 - 0.4 * settle;
            for y in 0..ROWS {
                for x in 0..COLS {
                    let cell = Cell::new(x as i32, y as i32);
                    let color = if self.grid.is_blocked(cell) {
                        WALL
                    } else if let Some(order) = pane.search.order_of(&self.grid, cell) {
                        let age = self.ticks.saturating_sub(order.div_ceil(RATE)) as f32;
                        let glow = 0.17 + 0.6 * 18.0 / (18.0 + age);
                        mix(PANEL, CYAN, glow * strength)
                    } else if pane.search.is_open(&self.grid, cell) {
                        mix(PANEL, CYAN, 0.95 * strength * (1.0 - 0.6 * settle))
                    } else {
                        PANEL
                    };
                    canvas.rect(ox + x * CELL, oy + y * CELL, CELL, CELL, color);
                }
            }

            let place = |c: Cell| {
                let at = |o: usize, v: i32| o as f32 + (v as f32 + 0.5) * CELL as f32;
                (at(ox, c.x), at(oy, c.y))
            };
            let shown = pane.length * settle;
            canvas.path(&pane.path, shown, &place, 3.2, BACKGROUND, 0.75);
            canvas.path(&pane.path, shown, &place, 1.5, ACCENT, 1.0);

            // The goal ring breathes slowly.
            let beat = (self.ticks % 60) as f32 / 60.0;
            let pulse = 1.0 - (2.0 * beat - 1.0).abs();
            let goal = place(self.goal);
            canvas.disc(goal, 6.0 + 1.5 * pulse, BACKGROUND, 0.9);
            canvas.disc(goal, 5.0 + 1.5 * pulse, ACCENT, 1.0);
            canvas.disc(goal, 3.0 + 1.0 * pulse, BACKGROUND, 1.0);
            canvas.disc(goal, 1.8, ACCENT, 1.0);
            let start = place(self.start);
            canvas.disc(start, 5.2, BACKGROUND, 0.9);
            canvas.disc(start, 3.8, LIGHT, 1.0);
        }
    }
}

fn pane_origin(i: usize) -> (usize, usize) {
    (
        MARGIN + (i % 2) * (COLS * CELL + GUTTER),
        MARGIN + (i / 2) * (ROWS * CELL + GUTTER),
    )
}

/// Map cell under a framebuffer pixel, whichever pane it is in.
fn cell_at(x: i32, y: i32) -> Option<Cell> {
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    (0..4).find_map(|i| {
        let (ox, oy) = pane_origin(i);
        let cx = x.checked_sub(ox)? / CELL;
        let cy = y.checked_sub(oy)? / CELL;
        (cx < COLS && cy < ROWS).then(|| Cell::new(cx as i32, cy as i32))
    })
}

/// Drops the points in the middle of straight runs. Drawing one long line
/// instead of many short ones keeps its edges even.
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

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
}

impl Canvas<'_> {
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, color: Rgb) {
        let rgba = [color[0] as u8, color[1] as u8, color[2] as u8, 255];
        for row in self.pixels.chunks_exact_mut(WIDTH * 4).skip(y).take(h) {
            for pixel in row[x * 4..(x + w) * 4].chunks_exact_mut(4) {
                pixel.copy_from_slice(&rgba);
            }
        }
    }

    fn disc(&mut self, center: (f32, f32), radius: f32, color: Rgb, alpha: f32) {
        self.segment(center, center, radius, color, alpha);
    }

    /// Draws the first `shown` cells of length of a path.
    fn path(
        &mut self,
        path: &[Cell],
        shown: f32,
        place: &dyn Fn(Cell) -> (f32, f32),
        radius: f32,
        color: Rgb,
        alpha: f32,
    ) {
        let mut left = shown;
        for pair in path.windows(2) {
            if left <= 0.0 {
                break;
            }
            let length = pair[0].dist(pair[1]) as f32;
            let t = (left / length).min(1.0);
            let (a, b) = (place(pair[0]), place(pair[1]));
            let end = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            self.segment(a, end, radius, color, alpha);
            left -= length;
        }
    }

    /// Anti-aliased line with round ends.
    fn segment(&mut self, a: (f32, f32), b: (f32, f32), radius: f32, color: Rgb, alpha: f32) {
        let reach = radius + 1.0;
        let span = |p: f32, q: f32, limit: usize| {
            let lo = (p.min(q) - reach).max(0.0) as usize;
            let hi = ((p.max(q) + reach).max(0.0) as usize + 1).min(limit);
            lo..hi
        };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in span(a.1, b.1, HEIGHT) {
            for x in span(a.0, b.0, WIDTH) {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                let (ex, ey) = (px - t * dx, py - t * dy);
                let cover = (radius + 0.5 - (ex * ex + ey * ey).sqrt()).clamp(0.0, 1.0) * alpha;
                if cover > 0.0 {
                    let i = (y * WIDTH + x) * 4;
                    for (byte, c) in self.pixels[i..i + 3].iter_mut().zip(color) {
                        let old = f32::from(*byte);
                        *byte = (old + (c - old) * cover) as u8;
                    }
                }
            }
        }
    }
}
