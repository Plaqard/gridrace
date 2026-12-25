//! The occupancy grid and its line-of-sight test.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    pub x: i32,
    pub y: i32,
}

impl Cell {
    pub fn new(x: i32, y: i32) -> Self {
        Cell { x, y }
    }

    /// Straight-line distance between cell centres, in cells.
    pub fn dist(self, other: Cell) -> f64 {
        let dx = f64::from(self.x) - f64::from(other.x);
        let dy = f64::from(self.y) - f64::from(other.y);
        (dx * dx + dy * dy).sqrt()
    }
}

/// A rectangular grid of free and blocked cells. Everything outside it counts
/// as blocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
    blocked: Vec<bool>,
}

impl Grid {
    /// An empty grid. Sizes are clamped to 1..=65535 so that cell indices fit
    /// in 32 bits.
    pub fn new(width: usize, height: usize) -> Self {
        let width = width.clamp(1, 65_535);
        let height = height.clamp(1, 65_535);
        Grid {
            width,
            height,
            blocked: vec![false; width * height],
        }
    }

    /// Builds a grid from text rows: `#` is blocked, anything else is free.
    /// Short rows are padded with free cells.
    pub fn from_rows(rows: &[&str]) -> Self {
        let width = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        let mut grid = Grid::new(width, rows.len());
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                grid.set(x, y, c == '#');
            }
        }
        grid
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Number of cells, blocked ones included.
    pub fn cells(&self) -> usize {
        self.blocked.len()
    }

    /// Sets one cell. Coordinates outside the grid are ignored.
    pub fn set(&mut self, x: usize, y: usize, blocked: bool) {
        if x < self.width && y < self.height {
            self.blocked[y * self.width + x] = blocked;
        }
    }

    pub fn contains(&self, c: Cell) -> bool {
        c.x >= 0 && c.y >= 0 && (c.x as usize) < self.width && (c.y as usize) < self.height
    }

    pub fn is_blocked(&self, c: Cell) -> bool {
        !self.contains(c) || self.blocked[self.index(c)]
    }

    pub fn blocked_count(&self) -> usize {
        self.blocked.iter().filter(|b| **b).count()
    }

    /// Index of a cell that is inside the grid.
    pub(crate) fn index(&self, c: Cell) -> usize {
        c.y as usize * self.width + c.x as usize
    }

    pub(crate) fn cell(&self, index: usize) -> Cell {
        Cell::new((index % self.width) as i32, (index / self.width) as i32)
    }

    /// True if the straight segment between two cell centres only touches free
    /// cells. A segment that passes exactly through a corner needs both cells
    /// beside that corner to be free, which is the same rule the planners use
    /// for diagonal moves.
    pub fn line_of_sight(&self, a: Cell, b: Cell) -> bool {
        if self.is_blocked(a) || self.is_blocked(b) {
            return false;
        }
        let nx = i64::from((b.x - a.x).abs());
        let ny = i64::from((b.y - a.y).abs());
        let sx = (b.x - a.x).signum();
        let sy = (b.y - a.y).signum();
        let (mut ix, mut iy) = (0, 0);
        let mut c = a;
        while ix < nx || iy < ny {
            // Compares where the segment next crosses a vertical and a
            // horizontal cell edge.
            let order = (1 + 2 * ix) * ny - (1 + 2 * iy) * nx;
            if order == 0 {
                if self.is_blocked(Cell::new(c.x + sx, c.y))
                    || self.is_blocked(Cell::new(c.x, c.y + sy))
                {
                    return false;
                }
                c = Cell::new(c.x + sx, c.y + sy);
                ix += 1;
                iy += 1;
            } else if order < 0 {
                c.x += sx;
                ix += 1;
            } else {
                c.y += sy;
                iy += 1;
            }
            if self.is_blocked(c) {
                return false;
            }
        }
        true
    }

    /// Cells reachable from `from`, in breadth-first order. With no corner
    /// cutting, 4-connected and 8-connected reachability are the same.
    pub fn reachable(&self, from: Cell) -> Vec<Cell> {
        let mut seen = vec![false; self.cells()];
        self.flood(from, &mut seen)
    }

    /// The largest set of mutually reachable free cells.
    pub fn largest_region(&self) -> Vec<Cell> {
        let mut seen = vec![false; self.cells()];
        let mut best = Vec::new();
        for i in 0..self.cells() {
            if !seen[i] && !self.blocked[i] {
                let region = self.flood(self.cell(i), &mut seen);
                if region.len() > best.len() {
                    best = region;
                }
            }
        }
        best
    }

    fn flood(&self, from: Cell, seen: &mut [bool]) -> Vec<Cell> {
        let mut out = Vec::new();
        if self.is_blocked(from) {
            return out;
        }
        seen[self.index(from)] = true;
        let mut queue = VecDeque::from([from]);
        while let Some(c) = queue.pop_front() {
            out.push(c);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let n = Cell::new(c.x + dx, c.y + dy);
                if !self.is_blocked(n) && !seen[self.index(n)] {
                    seen[self.index(n)] = true;
                    queue.push_back(n);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sight_is_blocked_by_walls_and_corners() {
        let g = Grid::from_rows(&["....", ".#..", "...."]);
        let c = Cell::new;
        assert!(g.line_of_sight(c(0, 0), c(3, 0)));
        assert!(!g.line_of_sight(c(0, 1), c(2, 1)));
        assert!(!g.line_of_sight(c(0, 0), c(2, 2)));
        // Touches the corner of the blocked cell.
        assert!(!g.line_of_sight(c(0, 1), c(1, 0)));
        assert!(g.line_of_sight(c(2, 0), c(3, 1)));
        assert!(!g.line_of_sight(c(0, 0), c(4, 0)));
    }

    #[test]
    fn sight_is_symmetric() {
        let g = Grid::from_rows(&["..#...", "......", ".#..#.", "......", "...#.."]);
        for a in 0..g.cells() {
            for b in 0..g.cells() {
                let (a, b) = (g.cell(a), g.cell(b));
                assert_eq!(g.line_of_sight(a, b), g.line_of_sight(b, a));
            }
        }
    }

    #[test]
    fn regions() {
        let g = Grid::from_rows(&["..#.", "..#.", "..#."]);
        assert_eq!(g.largest_region().len(), 6);
        assert_eq!(g.reachable(Cell::new(3, 0)).len(), 3);
        assert!(g.reachable(Cell::new(2, 0)).is_empty());
    }
}
