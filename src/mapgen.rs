//! Seeded random maps.

use crate::grid::{Cell, Grid};
use crate::rng::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    /// Rooms split by walls, with doors and a few pillars.
    Rooms,
    /// A maze with some walls removed, so there is more than one route.
    Maze,
    /// Boxes and discs dropped at random.
    Scatter,
    /// Winding natural-looking caverns.
    Caves,
}

impl MapKind {
    pub const ALL: [MapKind; 4] = [
        MapKind::Rooms,
        MapKind::Maze,
        MapKind::Scatter,
        MapKind::Caves,
    ];

    pub fn name(self) -> &'static str {
        match self {
            MapKind::Rooms => "rooms",
            MapKind::Maze => "maze",
            MapKind::Scatter => "scatter",
            MapKind::Caves => "caves",
        }
    }
}

/// Smallest side that gets a real map; anything smaller is returned empty.
pub const MIN_SIDE: usize = 12;

/// The same arguments always give the same map.
pub fn generate(kind: MapKind, width: usize, height: usize, seed: u64) -> Grid {
    let mut grid = Grid::new(width, height);
    if grid.width() < MIN_SIDE || grid.height() < MIN_SIDE {
        return grid;
    }
    let mut rng = Rng::new(seed);
    border(&mut grid);
    match kind {
        MapKind::Rooms => rooms(&mut grid, &mut rng),
        MapKind::Maze => maze(&mut grid, &mut rng),
        MapKind::Scatter => scatter(&mut grid, &mut rng),
        MapKind::Caves => caves(&mut grid, &mut rng),
    }
    grid
}

/// Picks two mutually reachable cells, preferring pairs that are far apart.
/// `None` if no region has two free cells.
pub fn pick_endpoints(grid: &Grid, rng: &mut Rng) -> Option<(Cell, Cell)> {
    pick_in(&grid.largest_region(), grid, rng)
}

/// [`pick_endpoints`] for a region that is already known.
pub fn pick_in(region: &[Cell], grid: &Grid, rng: &mut Rng) -> Option<(Cell, Cell)> {
    if region.len() < 2 {
        return None;
    }
    let far = 0.55 * (grid.width() as f64).hypot(grid.height() as f64);
    let mut best = (region[0], region[region.len() - 1]);
    for _ in 0..40 {
        let pair = (
            region[rng.below(region.len())],
            region[rng.below(region.len())],
        );
        if pair.0.dist(pair.1) >= far {
            return Some(pair);
        }
        if pair.0.dist(pair.1) > best.0.dist(best.1) {
            best = pair;
        }
    }
    Some(best)
}

/// Picks a cell that can be reached from `from`, preferring distant ones.
/// `None` if there is no other reachable cell.
pub fn pick_partner(grid: &Grid, from: Cell, rng: &mut Rng) -> Option<Cell> {
    let mut region = grid.reachable(from);
    region.retain(|c| *c != from);
    let mut best = *region.get(rng.below(region.len()))?;
    for _ in 0..4 {
        let c = region[rng.below(region.len())];
        if c.dist(from) > best.dist(from) {
            best = c;
        }
    }
    Some(best)
}

fn border(grid: &mut Grid) {
    let (w, h) = (grid.width(), grid.height());
    fill(grid, 0, 0, w, 1, true);
    fill(grid, 0, h - 1, w, 1, true);
    fill(grid, 0, 0, 1, h, true);
    fill(grid, w - 1, 0, 1, h, true);
}

fn fill(grid: &mut Grid, x: usize, y: usize, w: usize, h: usize, blocked: bool) {
    for cy in y..y + h {
        for cx in x..x + w {
            grid.set(cx, cy, blocked);
        }
    }
}

fn blocked(grid: &Grid, x: usize, y: usize) -> bool {
    grid.is_blocked(Cell::new(x as i32, y as i32))
}

/// Splits the floor into rooms again and again. Every wall gets a door, and no
/// wall ends in an existing door, so the whole floor stays connected.
fn rooms(grid: &mut Grid, rng: &mut Rng) {
    let (w, h) = (grid.width(), grid.height());
    let min_room = (w.min(h) / 7).max(5);
    let door = (min_room / 3).max(2);
    // Free rectangles still to be split: x, y, width, height.
    let mut todo = vec![(1, 1, w - 2, h - 2)];
    while let Some((x, y, rw, rh)) = todo.pop() {
        let vertical = if rw * 4 > rh * 5 {
            true
        } else if rh * 4 > rw * 5 {
            false
        } else {
            rng.chance(50)
        };
        let (along, across) = if vertical { (rw, rh) } else { (rh, rw) };
        if along < 2 * min_room + 1 {
            continue;
        }
        let wall = (0..12).find_map(|_| {
            let at = rng.range(min_room, along - min_room - 1);
            let ends_solid = if vertical {
                blocked(grid, x + at, y - 1) && blocked(grid, x + at, y + rh)
            } else {
                blocked(grid, x - 1, y + at) && blocked(grid, x + rw, y + at)
            };
            ends_solid.then_some(at)
        });
        let Some(at) = wall else { continue };
        let doors = if across > 3 * min_room { 2 } else { 1 };
        if vertical {
            fill(grid, x + at, y, 1, rh, true);
            todo.push((x, y, at, rh));
            todo.push((x + at + 1, y, rw - at - 1, rh));
        } else {
            fill(grid, x, y + at, rw, 1, true);
            todo.push((x, y, rw, at));
            todo.push((x, y + at + 1, rw, rh - at - 1));
        }
        for _ in 0..doors {
            let d = rng.below(across - door + 1);
            if vertical {
                fill(grid, x + at, y + d, 1, door, false);
            } else {
                fill(grid, x + d, y + at, door, 1, false);
            }
        }
    }

    // Pillars go only where the ring around them is free, so they can never
    // close a door or cut a room in two.
    let (small, large) = (1 + min_room / 9, (min_room / 3).max(3));
    for _ in 0..w * h / 80 {
        let (pw, ph) = (rng.range(small, large), rng.range(small, large));
        let (x, y) = (rng.range(1, w - 2), rng.range(1, h - 2));
        let clear = (y - 1..=y + ph).all(|cy| (x - 1..=x + pw).all(|cx| !blocked(grid, cx, cy)));
        if clear {
            fill(grid, x, y, pw, ph, true);
        }
    }
}

/// Depth-first maze. Corridors are three cells wide, more on large maps.
fn maze(grid: &mut Grid, rng: &mut Rng) {
    let (w, h) = (grid.width(), grid.height());
    let pitch = (w.min(h) / 13).max(4);
    let (nx, ny) = (((w - 1) / pitch).max(2), ((h - 1) / pitch).max(2));
    // Wall lines are spread evenly so that any map size fits.
    let line_x = |i: usize| i * (w - 1) / nx;
    let line_y = |i: usize| i * (h - 1) / ny;
    for i in 0..=nx {
        fill(grid, line_x(i), 0, 1, h, true);
    }
    for i in 0..=ny {
        fill(grid, 0, line_y(i), w, 1, true);
    }
    let open_right = |grid: &mut Grid, x: usize, y: usize| {
        let len = line_y(y + 1) - line_y(y) - 1;
        fill(grid, line_x(x + 1), line_y(y) + 1, 1, len, false);
    };
    let open_down = |grid: &mut Grid, x: usize, y: usize| {
        let len = line_x(x + 1) - line_x(x) - 1;
        fill(grid, line_x(x) + 1, line_y(y + 1), len, 1, false);
    };

    let mut seen = vec![false; nx * ny];
    let mut stack = vec![(rng.below(nx), rng.below(ny))];
    seen[stack[0].1 * nx + stack[0].0] = true;
    while let Some(&(x, y)) = stack.last() {
        let mut options = Vec::with_capacity(4);
        if x > 0 && !seen[y * nx + x - 1] {
            options.push((x - 1, y));
        }
        if x + 1 < nx && !seen[y * nx + x + 1] {
            options.push((x + 1, y));
        }
        if y > 0 && !seen[(y - 1) * nx + x] {
            options.push((x, y - 1));
        }
        if y + 1 < ny && !seen[(y + 1) * nx + x] {
            options.push((x, y + 1));
        }
        if options.is_empty() {
            stack.pop();
            continue;
        }
        let (tx, ty) = options[rng.below(options.len())];
        if ty == y {
            open_right(grid, x.min(tx), y);
        } else {
            open_down(grid, x, y.min(ty));
        }
        seen[ty * nx + tx] = true;
        stack.push((tx, ty));
    }

    for y in 0..ny {
        for x in 0..nx {
            if x + 1 < nx && rng.chance(5) {
                open_right(grid, x, y);
            }
            if y + 1 < ny && rng.chance(5) {
                open_down(grid, x, y);
            }
        }
    }
}

/// Drops obstacles one at a time until about a quarter of the floor is covered.
/// Their size grows with the map, so large maps do not need more of them.
fn scatter(grid: &mut Grid, rng: &mut Rng) {
    let (w, h) = (grid.width(), grid.height());
    let target = grid.blocked_count() + w * h * 27 / 100;
    let biggest = (w.min(h) / 9).max(3);
    while grid.blocked_count() < target {
        let (x, y) = (rng.range(1, w - 2), rng.range(1, h - 2));
        if rng.chance(55) {
            let (bw, bh) = (rng.range(1, biggest), rng.range(1, biggest));
            fill(grid, x, y, bw, bh, true);
            continue;
        }
        let r = rng.range(1, biggest / 2 + 1) as i32;
        for dy in -r..=r {
            for dx in -r..=r {
                let (cx, cy) = (x as i32 + dx, y as i32 + dy);
                if dx * dx + dy * dy <= r * r + r && cx >= 0 && cy >= 0 {
                    grid.set(cx as usize, cy as usize, true);
                }
            }
        }
    }
}

/// Random noise smoothed until it forms caverns. Pockets that cannot be reached
/// from the main cavern are filled in.
fn caves(grid: &mut Grid, rng: &mut Rng) {
    let (w, h) = (grid.width(), grid.height());
    let mut best = Vec::new();
    // Noise sometimes splits into small caverns, so try a few times.
    for _ in 0..6 {
        let mut cave = Grid::new(w, h);
        border(&mut cave);
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                cave.set(x, y, rng.chance(45));
            }
        }
        for _ in 0..5 {
            let before = cave.clone();
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let walls = (y - 1..=y + 1)
                        .flat_map(|cy| (x - 1..=x + 1).map(move |cx| (cx, cy)))
                        .filter(|(cx, cy)| blocked(&before, *cx, *cy))
                        .count();
                    cave.set(x, y, walls >= 5);
                }
            }
        }
        let region = cave.largest_region();
        if region.len() > best.len() {
            best = region;
        }
        if best.len() * 100 > w * h * 40 {
            break;
        }
    }
    if best.len() < 2 {
        return;
    }
    fill(grid, 0, 0, w, h, true);
    for c in best {
        grid.set(c.x as usize, c.y as usize, false);
    }
}
