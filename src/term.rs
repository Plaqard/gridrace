//! Draws a map and a path as Unicode text. Each character covers two rows.

use crate::grid::{Cell, Grid};
use crate::planner::Search;

/// Renders at most `columns` characters per line. Larger maps are shrunk by a
/// whole factor, and a shrunk cell is a wall if any cell under it is.
pub fn draw(grid: &Grid, search: &Search, start: Cell, goal: Cell, columns: usize) -> String {
    let scale = grid.width().div_ceil(columns.max(1));
    let cols = grid.width().div_ceil(scale);
    let half_rows = grid.height().div_ceil(scale);
    let rows = half_rows.div_ceil(2);

    let mut wall = vec![false; cols * (half_rows + 1)];
    let mut seen = vec![false; cols * rows];
    for y in 0..grid.height() {
        for x in 0..grid.width() {
            let cell = Cell::new(x as i32, y as i32);
            let (cx, cy) = (x / scale, y / scale);
            wall[cy * cols + cx] |= grid.is_blocked(cell);
            seen[cy / 2 * cols + cx] |= search.order_of(grid, cell).is_some();
        }
    }

    let mut marks = vec![None; cols * rows];
    let slot = |c: Cell| c.y as usize / scale / 2 * cols + c.x as usize / scale;
    for pair in search.path(grid).unwrap_or_default().windows(2) {
        // Sample each segment often enough to touch every character it crosses.
        let steps = (pair[0].dist(pair[1]).ceil() as i32 * 2).max(1);
        for i in 0..=steps {
            let t = f64::from(i) / f64::from(steps);
            let at = |a: i32, b: i32| (f64::from(a) + f64::from(b - a) * t).round() as i32;
            marks[slot(Cell::new(
                at(pair[0].x, pair[1].x),
                at(pair[0].y, pair[1].y),
            ))] = Some('•');
        }
    }
    marks[slot(start)] = Some('S');
    marks[slot(goal)] = Some('G');

    let mut out = String::new();
    for row in 0..rows {
        for col in 0..cols {
            let i = row * cols + col;
            let top = wall[2 * row * cols + col];
            let bottom = wall[(2 * row + 1) * cols + col];
            out.push(match (marks[i], top, bottom) {
                (Some(mark), _, _) => mark,
                (None, true, true) => '█',
                (None, true, false) => '▀',
                (None, false, true) => '▄',
                (None, false, false) if seen[i] => '·',
                (None, false, false) => ' ',
            });
        }
        out.push('\n');
    }
    out
}
