use gridrace::mapgen::{generate, pick_endpoints, MapKind};
use gridrace::rng::Rng;
use gridrace::{Cell, Grid, Planner, Search, Status};

const EPS: f64 = 1e-6;

fn solve(planner: Planner, grid: &Grid, start: Cell, goal: Cell) -> Search {
    let mut search = Search::new(planner, grid, start, goal);
    search.run(grid);
    search
}

fn length(planner: Planner, grid: &Grid, start: Cell, goal: Cell) -> Option<f64> {
    solve(planner, grid, start, goal).path_length(grid)
}

/// Random maps of every kind and several sizes, with reachable endpoints.
fn cases(count: u64) -> impl Iterator<Item = (Grid, Cell, Cell)> {
    (0..count).map(|seed| {
        let mut rng = Rng::new(seed ^ 0xabcd);
        let kind = MapKind::ALL[seed as usize % 4];
        let grid = generate(kind, rng.range(12, 80), rng.range(12, 60), seed);
        let (start, goal) = pick_endpoints(&grid, &mut rng).expect("map has free space");
        (grid, start, goal)
    })
}

#[test]
fn astar_matches_dijkstra() {
    for (grid, start, goal) in cases(600) {
        let dijkstra = solve(Planner::Dijkstra, &grid, start, goal);
        let astar = solve(Planner::AStar, &grid, start, goal);
        let (d, a) = (dijkstra.path_length(&grid), astar.path_length(&grid));
        assert!((d.unwrap() - a.unwrap()).abs() < EPS, "{d:?} vs {a:?}");
        assert!(astar.expanded() <= dijkstra.expanded());
    }
}

/// Checks Dijkstra against a separate, very plain shortest-path method.
#[test]
fn dijkstra_matches_bellman_ford() {
    for seed in 0..30 {
        let grid = generate(MapKind::ALL[seed as usize % 4], 20, 16, seed);
        let (start, goal) = pick_endpoints(&grid, &mut Rng::new(seed)).unwrap();
        let (w, h) = (grid.width() as i32, grid.height() as i32);
        let mut cost = vec![f64::INFINITY; grid.cells()];
        cost[(start.y * w + start.x) as usize] = 0.0;
        loop {
            let mut changed = false;
            for i in 0..w * h {
                let c = Cell::new(i % w, i / w);
                for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                    let n = Cell::new(c.x + dx, c.y + dy);
                    let sides = [c, n, Cell::new(n.x, c.y), Cell::new(c.x, n.y)];
                    if sides.iter().any(|s| grid.is_blocked(*s)) {
                        continue;
                    }
                    let (a, b) = (i as usize, (n.y * w + n.x) as usize);
                    let step = c.dist(n);
                    for (from, to) in [(a, b), (b, a)] {
                        if cost[from] + step < cost[to] - 1e-9 {
                            cost[to] = cost[from] + step;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        let expected = cost[(goal.y * w + goal.x) as usize];
        let got = length(Planner::Dijkstra, &grid, start, goal).unwrap();
        assert!((got - expected).abs() < EPS, "{got} vs {expected}");
    }
}

#[test]
fn paths_are_valid_and_lengths_add_up() {
    for (grid, start, goal) in cases(300) {
        for planner in Planner::ALL {
            let search = solve(planner, &grid, start, goal);
            let path = search.path(&grid).expect("endpoints are connected");
            assert_eq!((path[0], path[path.len() - 1]), (start, goal));
            let mut total = 0.0;
            for pair in path.windows(2) {
                assert!(grid.line_of_sight(pair[0], pair[1]), "{planner:?} {pair:?}");
                if planner != Planner::ThetaStar {
                    let (dx, dy) = (pair[0].x - pair[1].x, pair[0].y - pair[1].y);
                    assert_eq!(dx.abs().max(dy.abs()), 1);
                }
                total += pair[0].dist(pair[1]);
            }
            assert!((total - search.path_length(&grid).unwrap()).abs() < EPS);
        }
    }
}

#[test]
fn theta_star_is_shorter_on_average_and_greedy_is_never_shorter() {
    let (mut astar_sum, mut theta_sum) = (0.0, 0.0);
    for (grid, start, goal) in cases(300) {
        let astar = length(Planner::AStar, &grid, start, goal).unwrap();
        let theta = length(Planner::ThetaStar, &grid, start, goal).unwrap();
        let greedy = length(Planner::Greedy, &grid, start, goal).unwrap();
        assert!(greedy >= astar - EPS);
        assert!(theta >= start.dist(goal) - EPS);
        astar_sum += astar;
        theta_sum += theta;
    }
    assert!(theta_sum < astar_sum, "{theta_sum} vs {astar_sum}");
}

#[test]
fn theta_star_goes_straight_on_an_empty_grid() {
    let grid = Grid::new(30, 30);
    let (a, b) = (Cell::new(1, 2), Cell::new(27, 13));
    let search = solve(Planner::ThetaStar, &grid, a, b);
    assert_eq!(search.path(&grid).unwrap(), vec![a, b]);
}

#[test]
fn walled_off_goal_has_no_path() {
    // The diagonal gap at the ring's corner must not leak either.
    let grid = Grid::from_rows(&[
        ".......", //
        "...##..", "..#..#.", "..#..#.", "...##..", ".......",
    ]);
    for planner in Planner::ALL {
        let search = solve(planner, &grid, Cell::new(0, 0), Cell::new(3, 2));
        assert_eq!(search.status(), Status::NoPath, "{planner:?}");
        assert!(search.path(&grid).is_none());
        assert!(search.path_length(&grid).is_none());
        assert!(search.expanded() > 0);
    }
}

#[test]
fn odd_endpoints() {
    let grid = Grid::from_rows(&["..#", "..."]);
    let free = Cell::new(0, 0);
    for planner in Planner::ALL {
        for bad in [Cell::new(2, 0), Cell::new(-1, 0), Cell::new(0, 99)] {
            assert_eq!(solve(planner, &grid, free, bad).status(), Status::NoPath);
            assert_eq!(solve(planner, &grid, bad, free).status(), Status::NoPath);
        }
        let same = solve(planner, &grid, free, free);
        assert_eq!(same.path(&grid), Some(vec![free]));
        assert_eq!(same.path_length(&grid), Some(0.0));
    }
}

#[test]
fn stepping_equals_running() {
    for (grid, start, goal) in cases(30) {
        for planner in Planner::ALL {
            let whole = solve(planner, &grid, start, goal);
            let mut stepped = Search::new(planner, &grid, start, goal);
            let mut last = 0;
            while stepped.step(&grid, 3) == Status::Running {
                assert_eq!(stepped.expanded(), last + 3);
                last = stepped.expanded();
            }
            assert_eq!(stepped.path(&grid), whole.path(&grid));
            assert_eq!(stepped.expanded(), whole.expanded());
        }
    }
}

#[test]
fn maps_repeat_by_seed_and_are_usable() {
    for kind in MapKind::ALL {
        for seed in 0..60 {
            let grid = generate(kind, 59, 39, seed);
            assert_eq!(grid, generate(kind, 59, 39, seed));
            assert_ne!(grid, generate(kind, 59, 39, seed + 1));
            let free = grid.cells() - grid.blocked_count();
            let region = grid.largest_region().len();
            if kind == MapKind::Scatter {
                assert!(region * 2 > free, "{kind:?} {seed}: {region} of {free}");
            } else {
                assert_eq!(region, free, "{kind:?} {seed} is not connected");
            }
        }
    }
}

#[test]
fn map_sizes_from_tiny_to_large() {
    for kind in MapKind::ALL {
        for (w, h) in [(0, 0), (1, 1), (5, 40), (12, 12), (13, 200), (400, 12)] {
            let grid = generate(kind, w, h, 7);
            assert_eq!((grid.width(), grid.height()), (w.max(1), h.max(1)));
        }
    }
}

#[test]
fn scatter_density_does_not_depend_on_size() {
    for (w, h) in [(59, 39), (300, 300), (1000, 800)] {
        let grid = generate(MapKind::Scatter, w, h, 1);
        let share = grid.blocked_count() as f64 / grid.cells() as f64;
        assert!((0.2..0.4).contains(&share), "{w}x{h}: {share}");
    }
}
