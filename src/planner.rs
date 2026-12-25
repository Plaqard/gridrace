//! Four planners behind one steppable search.
//!
//! They share the same loop (pop the best open cell, close it, relax its
//! neighbours) and differ only in the priority and in how parents are chosen.

use crate::grid::{Cell, Grid};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Planner {
    /// Uniform-cost search. No heuristic.
    Dijkstra,
    /// Cost so far plus the octile distance to the goal.
    AStar,
    /// Octile distance to the goal only. Fast, but paths can be poor.
    Greedy,
    /// A* whose parents may be any visible cell, giving any-angle paths.
    ThetaStar,
}

impl Planner {
    pub const ALL: [Planner; 4] = [
        Planner::Dijkstra,
        Planner::AStar,
        Planner::Greedy,
        Planner::ThetaStar,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Planner::Dijkstra => "Dijkstra",
            Planner::AStar => "A*",
            Planner::Greedy => "Greedy",
            Planner::ThetaStar => "Theta*",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Found,
    NoPath,
}

/// Heap entry, ordered so that the lowest `f` pops first. Ties go to the
/// larger `g` (closer to the goal), then the lower index, so runs repeat.
#[derive(Clone, Copy)]
struct Open {
    f: f64,
    g: f64,
    index: u32,
}

impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .total_cmp(&self.f)
            .then(self.g.total_cmp(&other.g))
            .then(other.index.cmp(&self.index))
    }
}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Open {}

/// One search in progress. The grid is passed to [`Search::step`], so several
/// searches can share a map; pass the same, unchanged grid every time.
#[derive(Clone)]
pub struct Search {
    planner: Planner,
    start: Cell,
    goal: Cell,
    status: Status,
    heap: BinaryHeap<Open>,
    cost: Vec<f64>,
    parent: Vec<u32>,
    /// 1-based expansion order; 0 means not expanded yet.
    order: Vec<u32>,
    expanded: u32,
}

impl Search {
    /// A blocked or out-of-range start or goal gives a search that has already
    /// ended with [`Status::NoPath`].
    pub fn new(planner: Planner, grid: &Grid, start: Cell, goal: Cell) -> Self {
        let mut search = Search {
            planner,
            start,
            goal,
            status: Status::NoPath,
            heap: BinaryHeap::new(),
            cost: vec![f64::INFINITY; grid.cells()],
            parent: vec![0; grid.cells()],
            order: vec![0; grid.cells()],
            expanded: 0,
        };
        if !grid.is_blocked(start) && !grid.is_blocked(goal) {
            search.status = Status::Running;
            let index = grid.index(start);
            search.open(index, index, 0.0, start);
        }
        search
    }

    fn open(&mut self, index: usize, parent: usize, g: f64, cell: Cell) {
        self.cost[index] = g;
        self.parent[index] = parent as u32;
        let f = match self.planner {
            Planner::Dijkstra => g,
            Planner::AStar => g + octile(cell, self.goal),
            Planner::Greedy => octile(cell, self.goal),
            Planner::ThetaStar => g + cell.dist(self.goal),
        };
        self.heap.push(Open {
            f,
            g,
            index: index as u32,
        });
    }

    /// Expands up to `n` cells and returns the status afterwards.
    pub fn step(&mut self, grid: &Grid, n: usize) -> Status {
        for _ in 0..n {
            if self.status != Status::Running {
                break;
            }
            self.expand_one(grid);
        }
        self.status
    }

    /// Runs until the goal is found or the open list is empty.
    pub fn run(&mut self, grid: &Grid) -> Status {
        while self.step(grid, 4096) == Status::Running {}
        self.status
    }

    fn expand_one(&mut self, grid: &Grid) {
        let index = loop {
            match self.heap.pop() {
                // Skip entries left behind when a cheaper route was found.
                Some(open) if self.order[open.index as usize] != 0 => {}
                Some(open) => break open.index as usize,
                None => {
                    self.status = Status::NoPath;
                    return;
                }
            }
        };
        self.expanded += 1;
        self.order[index] = self.expanded;
        let cell = grid.cell(index);
        if cell == self.goal {
            self.status = Status::Found;
            return;
        }

        for dy in -1..=1 {
            for dx in -1..=1 {
                let next = Cell::new(cell.x + dx, cell.y + dy);
                if next == cell || grid.is_blocked(next) {
                    continue;
                }
                // No corner cutting: both cells beside a diagonal move must be
                // free. For straight moves this rechecks `cell` and `next`.
                if grid.is_blocked(Cell::new(cell.x + dx, cell.y))
                    || grid.is_blocked(Cell::new(cell.x, cell.y + dy))
                {
                    continue;
                }
                let ni = grid.index(next);
                if self.order[ni] == 0 {
                    self.relax(grid, (index, cell), (ni, next));
                }
            }
        }
    }

    fn relax(&mut self, grid: &Grid, from: (usize, Cell), to: (usize, Cell)) {
        // Greedy ignores cost, so the first route to a cell is kept.
        if self.planner == Planner::Greedy && self.cost[to.0].is_finite() {
            return;
        }
        let mut via = from;
        if self.planner == Planner::ThetaStar {
            let p = self.parent[from.0] as usize;
            let grandparent = grid.cell(p);
            // The line-of-sight test is the slow part, so only run it when the
            // shortcut would be an improvement.
            if self.cost[p] + grandparent.dist(to.1) < self.cost[to.0]
                && grid.line_of_sight(grandparent, to.1)
            {
                via = (p, grandparent);
            }
        }
        let g = self.cost[via.0] + via.1.dist(to.1);
        if g < self.cost[to.0] {
            self.open(to.0, via.0, g, to.1);
        }
    }

    pub fn planner(&self) -> Planner {
        self.planner
    }

    pub fn status(&self) -> Status {
        self.status
    }

    /// Cells expanded so far, the goal included once it is reached.
    pub fn expanded(&self) -> u32 {
        self.expanded
    }

    /// When a cell was expanded, counting from 1. `None` if it has not been.
    pub fn order_of(&self, grid: &Grid, c: Cell) -> Option<u32> {
        if !grid.contains(c) {
            return None;
        }
        self.order.get(grid.index(c)).copied().filter(|o| *o != 0)
    }

    /// True for cells that have been reached but not expanded.
    pub fn is_open(&self, grid: &Grid, c: Cell) -> bool {
        grid.contains(c) && {
            let i = grid.index(c);
            self.order.get(i) == Some(&0) && self.cost[i].is_finite()
        }
    }

    /// Calls `f(cell index, expansion order or 0, cost so far)` for every
    /// cell that has been reached.
    pub(crate) fn each_cell(&self, mut f: impl FnMut(usize, u32, f64)) {
        for (i, (order, cost)) in self.order.iter().zip(&self.cost).enumerate() {
            if cost.is_finite() {
                f(i, *order, *cost);
            }
        }
    }

    /// Path length in cells, once found.
    pub fn path_length(&self, grid: &Grid) -> Option<f64> {
        (self.status == Status::Found).then(|| self.cost[grid.index(self.goal)])
    }

    /// Path from start to goal, once found. Theta* returns only its turning
    /// points; the others return every cell.
    pub fn path(&self, grid: &Grid) -> Option<Vec<Cell>> {
        if self.status != Status::Found {
            return None;
        }
        let mut path = vec![self.goal];
        let mut cell = self.goal;
        while cell != self.start {
            cell = grid.cell(self.parent[grid.index(cell)] as usize);
            path.push(cell);
        }
        path.reverse();
        Some(path)
    }
}

/// Shortest 8-connected distance on an empty grid.
fn octile(a: Cell, b: Cell) -> f64 {
    let dx = (f64::from(a.x) - f64::from(b.x)).abs();
    let dy = (f64::from(a.y) - f64::from(b.y)).abs();
    dx.max(dy) + (std::f64::consts::SQRT_2 - 1.0) * dx.min(dy)
}
