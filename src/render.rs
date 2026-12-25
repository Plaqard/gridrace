//! Software renderer for the demo.
//!
//! Each pane is built in three layers:
//! 1. a backdrop (floor, raised walls, shadows), drawn once per map;
//! 2. two small light fields with one value per map cell: the colour of the
//!    explored floor, and a blurred glow that also falls on the walls. They are
//!    scaled up smoothly while the backdrop is copied to the screen;
//! 3. sharp anti-aliased details: path, runner, rings.

use crate::grid::{Cell, Grid};

pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 640;

/// Pixels per map cell.
pub const CELL: usize = 4;
pub const COLS: usize = 118;
pub const ROWS: usize = 78;
const CELLS: usize = COLS * ROWS;
const PANE_W: usize = COLS * CELL;
const PANE_H: usize = ROWS * CELL;
const MARGIN: usize = 4;
const GUTTER: usize = 8;

pub type Rgb = [f32; 3];
pub type Field = Vec<Rgb>;

pub const BACKGROUND: u32 = 0xff0a_0806;
pub const ACCENT: Rgb = [255.0, 106.0, 61.0];
pub const HOT: Rgb = [255.0, 226.0, 196.0];
pub const LIGHT: Rgb = [236.0, 232.0, 225.0];

pub fn new_field() -> Field {
    vec![[0.0; 3]; CELLS]
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

/// 0 below `a`, 1 above `b`, smooth in between.
pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn pane_origin(i: usize) -> (usize, usize) {
    (
        MARGIN + (i % 2) * (PANE_W + GUTTER),
        MARGIN + (i / 2) * (PANE_H + GUTTER),
    )
}

/// Map cell under a framebuffer pixel, whichever pane it is in.
pub fn cell_at(x: i32, y: i32) -> Option<Cell> {
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    (0..4).find_map(|i| {
        let (ox, oy) = pane_origin(i);
        let cx = x.checked_sub(ox)? / CELL;
        let cy = y.checked_sub(oy)? / CELL;
        (cx < COLS && cy < ROWS).then(|| Cell::new(cx as i32, cy as i32))
    })
}

/// True for the cells under the page's label in a pane's top-left corner.
pub fn under_label(c: Cell) -> bool {
    c.x < 34 && c.y < 10
}

/// Centre of a cell in pane pixels.
pub fn center(c: Cell) -> (f32, f32) {
    let at = |v: i32| (v as f32 + 0.5) * CELL as f32;
    (at(c.x), at(c.y))
}

fn pack(c: [u8; 3]) -> u32 {
    u32::from_le_bytes([c[0], c[1], c[2], 255])
}

/// Piecewise-linear colour ramp.
fn ramp(stops: &[(f32, Rgb)], x: f32) -> Rgb {
    for pair in stops.windows(2) {
        let ((x0, a), (x1, b)) = (pair[0], pair[1]);
        if x < x1 {
            return mix(a, b, ((x - x0) / (x1 - x0)).clamp(0.0, 1.0));
        }
    }
    stops.last().map_or([0.0; 3], |s| s.1)
}

const RAMP_STEPS: usize = 640;

/// Colours that do not depend on the map.
pub struct Palette {
    /// Explored floor colour by age, two entries per tick.
    floor: Vec<Rgb>,
    /// Light given off by age, two entries per tick.
    light: Vec<Rgb>,
    /// Compresses highlights instead of clipping them.
    tone: [u8; 1024],
}

impl Palette {
    pub fn new() -> Self {
        // Just expanded: white-cyan. Then cyan, deep teal, near-black blue.
        let floor = [
            (0.0, [205.0, 250.0, 250.0]),
            (3.0, [170.0, 242.0, 246.0]),
            (10.0, [88.0, 204.0, 218.0]),
            (30.0, [27.0, 116.0, 142.0]),
            (85.0, [11.0, 60.0, 86.0]),
            (260.0, [6.0, 27.0, 48.0]),
        ];
        let light = [
            (0.0, [125.0, 235.0, 250.0]),
            (8.0, [70.0, 180.0, 205.0]),
            (26.0, [12.0, 56.0, 74.0]),
            (90.0, [0.0, 5.0, 10.0]),
            (200.0, [0.0, 0.0, 0.0]),
        ];
        let table = |stops: &[(f32, Rgb)]| {
            (0..RAMP_STEPS)
                .map(|i| ramp(stops, i as f32 / 2.0))
                .collect()
        };
        let mut tone = [0; 1024];
        for (i, t) in tone.iter_mut().enumerate() {
            let x = i as f32;
            *t = if x <= 160.0 {
                x as u8
            } else {
                (160.0 + 95.0 * (1.0 - (-(x - 160.0) / 95.0).exp())) as u8
            };
        }
        Palette {
            floor: table(&floor),
            light: table(&light),
            tone,
        }
    }

    /// Floor colour and emitted light of a cell expanded `age` ticks ago.
    pub fn explored(&self, age: f32) -> (Rgb, Rgb) {
        let i = ((age * 2.0) as usize).min(RAMP_STEPS - 1);
        (self.floor[i], self.light[i])
    }
}

/// One backdrop pixel.
#[derive(Clone, Copy)]
struct Texel {
    color: [u8; 3],
    /// How much explored-floor colour shows here: 0 on walls.
    floor: u8,
    /// How strongly the glow lights this pixel.
    response: u8,
}

/// The parts of a pane that only change with the map.
pub struct Backdrop {
    texels: Vec<Texel>,
    /// (wall cell, free neighbour) pairs. Walls borrow their neighbours' floor
    /// colour so that it does not fade out before it reaches the wall.
    edges: Vec<(u32, u32)>,
}

impl Backdrop {
    pub fn new(grid: &Grid) -> Self {
        let blocked = |x: i32, y: i32| grid.is_blocked(Cell::new(x, y));

        let mut edges = Vec::new();
        // Distance from each wall cell to the nearest floor, up to a limit.
        let mut depth = vec![0u8; CELLS];
        for (i, d) in depth.iter_mut().enumerate() {
            let (x, y) = ((i % COLS) as i32, (i / COLS) as i32);
            if !blocked(x, y) {
                continue;
            }
            *d = 9;
            for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
                if !blocked(x + dx, y + dy) {
                    edges.push((i as u32, ((y + dy) * COLS as i32 + x + dx) as u32));
                    *d = 1;
                }
            }
        }
        for pass in 0..2 {
            for k in 0..CELLS {
                let i = if pass == 0 { k } else { CELLS - 1 - k };
                let (x, y) = (i % COLS, i / COLS);
                let mut near = depth[i];
                if x > 0 {
                    near = near.min(depth[i - 1] + 1);
                }
                if x + 1 < COLS {
                    near = near.min(depth[i + 1] + 1);
                }
                if y > 0 {
                    near = near.min(depth[i - COLS] + 1);
                }
                if y + 1 < ROWS {
                    near = near.min(depth[i + COLS] + 1);
                }
                depth[i] = near;
            }
        }

        // Wall coverage per pixel. Interpolating between cell centres and
        // cutting at one half rounds corners and smooths diagonal steps.
        let mut cover = vec![0.0f32; PANE_W * PANE_H];
        for py in 0..PANE_H {
            let (cy, fy) = split(py);
            for px in 0..PANE_W {
                let (cx, fx) = split(px);
                let v = |dx: i32, dy: i32| {
                    let x = (cx + dx).clamp(0, COLS as i32 - 1);
                    let y = (cy + dy).clamp(0, ROWS as i32 - 1);
                    f32::from(u8::from(blocked(x, y)))
                };
                let top = v(0, 0) + (v(1, 0) - v(0, 0)) * fx;
                let bottom = v(0, 1) + (v(1, 1) - v(0, 1)) * fx;
                let value = top + (bottom - top) * fy;
                cover[py * PANE_W + px] = ((value - 0.5) * 4.0 + 0.5).clamp(0.0, 1.0);
            }
        }
        let at = |x: i32, y: i32| {
            let x = x.clamp(0, PANE_W as i32 - 1) as usize;
            let y = y.clamp(0, PANE_H as i32 - 1) as usize;
            cover[y * PANE_W + x]
        };

        let mut texels = Vec::with_capacity(PANE_W * PANE_H);
        for y in 0..PANE_H as i32 {
            for x in 0..PANE_W as i32 {
                // Walls stand up one pixel and show a front face below.
                let top = at(x, y + 1);
                let front = at(x, y - 1).max(at(x, y)).max(top);

                let mut shadow = 0.0f32;
                if front < 1.0 {
                    for k in 1..=8 {
                        let s = at(x - k * 2 / 3, y - k) * (1.0 - k as f32 / 9.0);
                        shadow = shadow.max(s);
                    }
                }
                let dot = x % 24 == 14 && y % 24 == 14;
                let floor = if dot {
                    [34.0, 42.0, 50.0]
                } else {
                    [13.0, 17.0, 22.0]
                };
                let mut color = floor.map(|c| c * (1.0 - 0.75 * shadow));
                let mut response = 150.0 * (1.0 - 0.35 * shadow);

                color = mix(color, [30.0, 34.0, 41.0], front);
                response += (255.0 - response) * front;

                // Tops darken away from the edge, so thick walls read as solid.
                let ((cx, fx), (cy, fy)) = (split(x as usize), split(y as usize));
                let d = |dx: i32, dy: i32| {
                    let x = (cx + dx).clamp(0, COLS as i32 - 1) as usize;
                    let y = (cy + dy).clamp(0, ROWS as i32 - 1) as usize;
                    f32::from(depth[y * COLS + x])
                };
                let upper = d(0, 0) + (d(1, 0) - d(0, 0)) * fx;
                let lower = d(0, 1) + (d(1, 1) - d(0, 1)) * fx;
                let inside = ((upper + (lower - upper) * fy - 1.0) / 6.0).clamp(0.0, 1.0);
                let face = mix([84.0, 90.0, 99.0], [27.0, 31.0, 38.0], inside.sqrt());
                // A lit rim where the wall faces the light at the top left.
                let rim = (top - at(x - 1, y)).max(0.0);
                let face = mix(face, [150.0, 157.0, 166.0], rim * 0.8);
                color = mix(color, face, top);
                response += ((150.0 - 70.0 * inside) - response) * top;

                // Keep the corner under the page's label quiet.
                let label = smooth(150.0, 90.0, x as f32) * smooth(44.0, 22.0, y as f32);
                let calm = 1.0 - 0.72 * label;
                texels.push(Texel {
                    color: color.map(|c| (c * calm) as u8),
                    floor: ((1.0 - front) * 255.0 * calm) as u8,
                    response: (response * calm) as u8,
                });
            }
        }
        Backdrop { texels, edges }
    }

    /// Copies floor colour from free cells into the walls beside them.
    pub fn pad_walls(&self, field: &mut Field) {
        for (wall, _) in &self.edges {
            field[*wall as usize] = [0.0; 3];
        }
        for (wall, free) in &self.edges {
            let from = field[*free as usize];
            let to = &mut field[*wall as usize];
            *to = [0, 1, 2].map(|c| to[c].max(from[c]));
        }
    }
}

/// Cell whose centre is at or before this pixel, and the fraction towards the
/// next one.
fn split(pixel: usize) -> (i32, f32) {
    let at = (pixel as f32 + 0.5) / CELL as f32 - 0.5;
    (at.floor() as i32, at - at.floor())
}

/// Spreads light with a tight and a wide blur, leaving the sum in `light`.
pub struct Bloom {
    buffers: [Field; 3],
}

impl Bloom {
    pub fn new() -> Self {
        Bloom {
            buffers: [new_field(), new_field(), new_field()],
        }
    }

    pub fn spread(&mut self, light: &mut Field) {
        let [a, b, scratch] = &mut self.buffers;
        box_blur(light, a, scratch, 1);
        box_blur(a, light, scratch, 1);
        // `light` now holds the tight glow; the wide one is built from it.
        box_blur(light, a, scratch, 4);
        box_blur(a, b, scratch, 4);
        for (l, w) in light.iter_mut().zip(b) {
            *l = [0, 1, 2].map(|c| 0.42 * l[c] + 0.85 * w[c]);
        }
    }
}

/// Box blur with running sums, so the cost does not depend on the radius.
fn box_blur(src: &[Rgb], dst: &mut [Rgb], scratch: &mut [Rgb], r: usize) {
    let scale = 1.0 / ((2 * r + 1) * (2 * r + 1)) as f32;
    for (row, out) in src.chunks_exact(COLS).zip(scratch.chunks_exact_mut(COLS)) {
        let mut sum = [0.0; 3];
        for v in &row[..r] {
            add(&mut sum, v, 1.0);
        }
        for x in 0..COLS {
            if x + r < COLS {
                add(&mut sum, &row[x + r], 1.0);
            }
            if x > r {
                add(&mut sum, &row[x - r - 1], -1.0);
            }
            out[x] = sum;
        }
    }
    let mut sums = [[0.0; 3]; COLS];
    let add_row = |sums: &mut [Rgb; COLS], y: usize, sign: f32| {
        for (s, v) in sums.iter_mut().zip(&scratch[y * COLS..(y + 1) * COLS]) {
            add(s, v, sign);
        }
    };
    for y in 0..r {
        add_row(&mut sums, y, 1.0);
    }
    for (y, out) in dst.chunks_exact_mut(COLS).enumerate() {
        if y + r < ROWS {
            add_row(&mut sums, y + r, 1.0);
        }
        if y > r {
            add_row(&mut sums, y - r - 1, -1.0);
        }
        for (o, s) in out.iter_mut().zip(&sums) {
            *o = s.map(|c| c * scale);
        }
    }
}

fn add(to: &mut Rgb, v: &Rgb, scale: f32) {
    to[0] += v[0] * scale;
    to[1] += v[1] * scale;
    to[2] += v[2] * scale;
}

/// A finished path, prepared for drawing: every pixel near the line with its
/// brightness and how far along the path it is.
pub struct Trace {
    pixels: Vec<TracePixel>,
    /// (cell index, distance along the path) for the light it gives off.
    lights: Vec<(u32, f32)>,
    /// Corner points and their distance along the path, in cells.
    points: Vec<(Cell, f32)>,
    pub length: f32,
}

struct TracePixel {
    index: u32,
    along: f32,
    core: f32,
    halo: f32,
}

const TRACE_REACH: f32 = 6.0;

impl Trace {
    pub fn new(path: &[Cell]) -> Self {
        let mut points = Vec::with_capacity(path.len());
        let mut length = 0.0;
        for (i, c) in path.iter().enumerate() {
            if i > 0 {
                length += path[i - 1].dist(*c) as f32;
            }
            points.push((*c, length));
        }

        // Nearest squared distance and position along the path, per pixel.
        let mut nearest = vec![(f32::INFINITY, 0.0f32); PANE_W * PANE_H];
        let mut touched = Vec::new();
        let mut lights = Vec::new();
        for pair in points.windows(2) {
            let ((ca, sa), (cb, sb)) = (pair[0], pair[1]);
            let (a, b) = (center(ca), center(cb));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            // Walk along the longer axis and visit only pixels near the line.
            let steep = dy.abs() > dx.abs();
            let (a0, d0, d1, major, minor) = if steep {
                (a.1, dy, dx, PANE_H, PANE_W)
            } else {
                (a.0, dx, dy, PANE_W, PANE_H)
            };
            let a1 = if steep { a.0 } else { a.1 };
            let half = TRACE_REACH * 1.5;
            for m in span(
                a0.min(a0 + d0) - TRACE_REACH,
                a0.max(a0 + d0) + TRACE_REACH,
                major,
            ) {
                let t = ((m as f32 + 0.5 - a0) / d0).clamp(0.0, 1.0);
                let mid = a1 + d1 * t;
                for n in span(mid - half, mid + half, minor) {
                    let (x, y) = if steep { (n, m) } else { (m, n) };
                    let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                    let t = ((px * dx + py * dy) / len2).clamp(0.0, 1.0);
                    let (ex, ey) = (px - t * dx, py - t * dy);
                    let d2 = ex * ex + ey * ey;
                    let i = y * PANE_W + x;
                    if d2 < TRACE_REACH * TRACE_REACH && d2 < nearest[i].0 {
                        if nearest[i].0 == f32::INFINITY {
                            touched.push(i as u32);
                        }
                        nearest[i] = (d2, sa + (sb - sa) * t);
                    }
                }
            }
            let steps = (sb - sa).ceil().max(1.0) as usize;
            for k in 0..steps {
                let t = k as f32 / steps as f32;
                let x = (a.0 + dx * t) as usize / CELL;
                let y = (a.1 + dy * t) as usize / CELL;
                lights.push(((y * COLS + x) as u32, sa + (sb - sa) * t));
            }
        }
        let pixels = touched
            .into_iter()
            .map(|index| {
                let (d2, along) = nearest[index as usize];
                let d = d2.sqrt();
                TracePixel {
                    index,
                    along,
                    core: (2.1 - d).clamp(0.0, 1.0),
                    halo: (1.0 - d / TRACE_REACH).powi(2),
                }
            })
            .collect();
        Trace {
            pixels,
            lights,
            points,
            length,
        }
    }

    /// Pane pixel position at a distance along the path.
    pub fn position(&self, along: f32) -> (f32, f32) {
        for pair in self.points.windows(2) {
            let ((ca, sa), (cb, sb)) = (pair[0], pair[1]);
            if along <= sb {
                let t = ((along - sa) / (sb - sa)).clamp(0.0, 1.0);
                let (a, b) = (center(ca), center(cb));
                return (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            }
        }
        self.points.last().map_or((0.0, 0.0), |p| center(p.0))
    }
}

/// Brightness along a path at one moment, in cells from the start.
#[derive(Clone, Copy)]
pub struct Beam {
    /// The line is visible up to here.
    pub head: f32,
    /// Extra brightness of the leading pulse, 0 to 1.
    pub pulse: f32,
    /// Position of the runner, if it is out.
    pub runner: Option<f32>,
}

const PULSE_TAIL: f32 = 20.0;
pub const RUNNER_TAIL: f32 = 26.0;

impl Beam {
    /// (visibility, extra heat), each 0 to 1.
    fn at(&self, along: f32) -> (f32, f32) {
        let behind = self.head - along;
        if behind <= 0.0 {
            return (0.0, 0.0);
        }
        let tail = |behind: f32, length: f32| {
            let t = (1.0 - behind / length).max(0.0);
            if behind >= 0.0 {
                t * t
            } else {
                0.0
            }
        };
        let pulse = self.pulse * tail(behind, PULSE_TAIL);
        let runner = self.runner.map_or(0.0, |r| tail(r - along, RUNNER_TAIL));
        (behind.min(1.0), pulse.max(runner))
    }

    /// Adds the light of a path to a pane's light field.
    pub fn shine(&self, trace: &Trace, light: &mut Field) {
        for (cell, along) in &trace.lights {
            let (visible, heat) = self.at(*along);
            if visible > 0.0 {
                let color = mix(ACCENT, HOT, heat * 0.35);
                add(
                    &mut light[*cell as usize],
                    &color,
                    visible * (0.42 + 1.5 * heat),
                );
            }
        }
    }
}

/// Drawing access to one pane of the framebuffer.
pub struct PaneView<'a> {
    frame: &'a mut [u32],
    origin: usize,
}

impl<'a> PaneView<'a> {
    pub fn new(frame: &'a mut [u32], pane: usize) -> Self {
        let (ox, oy) = pane_origin(pane);
        PaneView {
            frame,
            origin: oy * WIDTH + ox,
        }
    }

    /// Lights the backdrop with the two fields and writes the whole pane.
    pub fn compose(&mut self, back: &Backdrop, floor: &Field, glow: &Field, tone: &Palette) {
        // Fixed point: field values carry 4 fractional bits, weights 8, and the
        // horizontal interpolation 3, hence the shifts by 15.
        type Pair = [i32; 6];
        const DITHER: [[i32; 4]; 4] =
            [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        let mut row = [[0i32; 6]; COLS + 2];
        for y in 0..PANE_H {
            let (cy, fy) = split(y);
            let r0 = cy.max(0) as usize * COLS;
            let r1 = (cy + 1).min(ROWS as i32 - 1) as usize * COLS;
            for x in 0..COLS {
                let (f0, f1) = (&floor[r0 + x], &floor[r1 + x]);
                let (g0, g1) = (&glow[r0 + x], &glow[r1 + x]);
                let v = |a: f32, b: f32| ((a + (b - a) * fy) * 16.0) as i32;
                row[x + 1] = [
                    v(f0[0], f1[0]),
                    v(f0[1], f1[1]),
                    v(f0[2], f1[2]),
                    v(g0[0], g1[0]),
                    v(g0[1], g1[1]),
                    v(g0[2], g1[2]),
                ];
            }
            row[0] = row[1];
            row[COLS + 1] = row[COLS];

            let start = self.origin + y * WIDTH;
            let out = &mut self.frame[start..start + PANE_W];
            let texels = &back.texels[y * PANE_W..(y + 1) * PANE_W];
            let dither = &DITHER[y % 4];
            for g in 0..=COLS {
                let (a, b): (&Pair, &Pair) = (&row[g], &row[g + 1]);
                let from = (g * CELL).saturating_sub(CELL / 2);
                let to = (g * CELL + CELL / 2).min(PANE_W);
                let (out, texels) = (&mut out[from..to], &texels[from..to]);
                if a.iter().chain(b).all(|v| *v == 0) {
                    for (o, t) in out.iter_mut().zip(texels) {
                        *o = pack(t.color);
                    }
                    continue;
                }
                let mut value = [0i32; 6];
                let mut step = [0i32; 6];
                for c in 0..6 {
                    let d = b[c] - a[c];
                    // The first group starts half way, at the pane's edge.
                    value[c] = 8 * a[c] + d;
                    step[c] = 2 * d;
                }
                for (k, (o, t)) in out.iter_mut().zip(texels).enumerate() {
                    let (wf, wg) = (i32::from(t.floor), i32::from(t.response));
                    let bias = dither[k] << 11;
                    let shade = |c: usize| {
                        let lit = wf * value[c] + wg * value[c + 3] + bias;
                        let sum = i32::from(t.color[c]) + (lit >> 15);
                        tone.tone[sum.clamp(0, 1023) as usize]
                    };
                    *o = pack([shade(0), shade(1), shade(2)]);
                    for c in 0..6 {
                        value[c] += step[c];
                    }
                }
            }
        }
    }

    pub fn trace(&mut self, trace: &Trace, beam: Beam) {
        for p in &trace.pixels {
            let (visible, heat) = beam.at(p.along);
            if visible > 0.0 {
                let i = p.index as usize;
                let color = mix(ACCENT, HOT, heat);
                self.blend(i, color, p.core * visible);
                self.glow(i, color, p.halo * visible * (0.3 + 0.7 * heat));
            }
        }
    }

    /// Soft additive blob.
    pub fn blob(&mut self, at: (f32, f32), radius: f32, color: Rgb, strength: f32) {
        self.each_near(at, radius, |view, i, d| {
            let t = 1.0 - d / radius;
            if t > 0.0 {
                view.glow(i, color, t * t * strength);
            }
        });
    }

    pub fn disc(&mut self, at: (f32, f32), radius: f32, color: Rgb, alpha: f32) {
        self.each_near(at, radius + 1.0, |view, i, d| {
            view.blend(i, color, (radius + 0.5 - d).clamp(0.0, 1.0) * alpha);
        });
    }

    /// Additive ring; `half` is half its line width.
    pub fn ring(&mut self, at: (f32, f32), radius: f32, half: f32, color: Rgb, strength: f32) {
        self.each_near(at, radius + half + 1.0, |view, i, d| {
            let t = (half + 0.5 - (d - radius).abs()).clamp(0.0, 1.0);
            view.glow(i, color, t * strength);
        });
    }

    /// Light along the inside of the pane's border.
    pub fn border(&mut self, color: Rgb, strength: f32) {
        const DEPTH: usize = 14;
        for y in 0..PANE_H {
            let dy = y.min(PANE_H - 1 - y);
            let mut x = 0;
            while x < PANE_W {
                let d = dy.min(x.min(PANE_W - 1 - x));
                if d >= DEPTH {
                    x = PANE_W - DEPTH;
                    continue;
                }
                let t = 1.0 - d as f32 / DEPTH as f32;
                let i = y * PANE_W + x;
                if d < 2 {
                    self.blend(i, color, 0.85 * strength);
                }
                self.glow(i, color, t * t * 0.4 * strength);
                x += 1;
            }
        }
    }

    fn each_near(&mut self, at: (f32, f32), reach: f32, mut f: impl FnMut(&mut Self, usize, f32)) {
        for y in span(at.1 - reach, at.1 + reach, PANE_H) {
            for x in span(at.0 - reach, at.0 + reach, PANE_W) {
                let (dx, dy) = (x as f32 + 0.5 - at.0, y as f32 + 0.5 - at.1);
                f(self, y * PANE_W + x, (dx * dx + dy * dy).sqrt());
            }
        }
    }

    fn pixel(&mut self, i: usize) -> &mut u32 {
        &mut self.frame[self.origin + (i / PANE_W) * WIDTH + i % PANE_W]
    }

    fn blend(&mut self, i: usize, color: Rgb, alpha: f32) {
        self.update(i, |old, c| old + (color[c] - old) * alpha);
    }

    /// Adds light, easing off as the pixel approaches full brightness.
    fn glow(&mut self, i: usize, color: Rgb, strength: f32) {
        self.update(i, |old, c| old + color[c] * strength * (1.0 - old / 255.0));
    }

    fn update(&mut self, i: usize, f: impl Fn(f32, usize) -> f32) {
        let pixel = self.pixel(i);
        let old = pixel.to_le_bytes();
        *pixel = pack([0, 1, 2].map(|c| f(f32::from(old[c]), c) as u8));
    }
}

fn span(lo: f32, hi: f32, limit: usize) -> std::ops::Range<usize> {
    let lo = lo.max(0.0) as usize;
    let hi = (hi.max(0.0) as usize + 1).min(limit);
    lo.min(hi)..hi
}

/// Mixes `frame` towards `old`: `keep` is 0 for all new, 256 for all old.
pub fn cross_fade(frame: &mut [u32], old: &[u32], keep: u32) {
    const RB: u32 = 0x00ff_00ff;
    let new = 256 - keep;
    for (n, o) in frame.iter_mut().zip(old) {
        // Two channels at a time; each has 8 spare bits above it.
        let rb = ((*n & RB) * new + (*o & RB) * keep) >> 8 & RB;
        let g = ((*n >> 8 & 0xff) * new + (*o >> 8 & 0xff) * keep) >> 8;
        *n = 0xff00_0000 | rb | g << 8;
    }
}
