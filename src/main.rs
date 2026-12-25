use gridrace::mapgen::{generate, pick_endpoints, pick_partner, MapKind, MIN_SIDE};
use gridrace::pgm::{self, Thresholds};
use gridrace::rng::Rng;
use gridrace::{term, Cell, Grid, Planner, Search, Status};
use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::process::ExitCode;
use std::time::{Duration, Instant};

const HELP: &str = "\
gridrace - race path planners on an occupancy grid

USAGE:
    gridrace [OPTIONS]

MAP:
    --map KIND        rooms, maze, scatter or caves (default: rooms)
    --size WxH        size of the generated map in cells (default: 80x40)
    --seed N          seed for the map, start and goal (default: 1)
    --pgm FILE        load a ROS map_server PGM instead of generating a map
    --occupied T      occupancy above T is an obstacle (default: 0.65)
    --free T          occupancy below T is free (default: 0.196)
    --negate          bright pixels are obstacles

RACE:
    --start X,Y       start cell; 0,0 is the top left (default: random)
    --goal X,Y        goal cell (default: random)
    --runs N          time each planner N times, report the median (default: 5)

OUTPUT:
    --draw PLANNER    draw the map and path: dijkstra, astar, greedy, theta, all
    --columns N       widest drawing, in characters (default: 100)
    -h, --help        show this help
    -V, --version     show the version

Unknown cells in a PGM (between the two thresholds) count as obstacles.
";

const MAX_SIDE: usize = 4096;

struct Options {
    kind: MapKind,
    size: (usize, usize),
    seed: u64,
    pgm: Option<String>,
    thresholds: Thresholds,
    start: Option<Cell>,
    goal: Option<Cell>,
    runs: usize,
    draw: Vec<Planner>,
    columns: usize,
}

enum Command {
    Print(String),
    Race(Options),
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).map(|a| {
        a.into_string()
            .map_err(|a| format!("argument is not valid UTF-8: {}", a.to_string_lossy()))
    });
    let output = args
        .collect::<Result<Vec<_>, _>>()
        .and_then(|args| parse_args(&args))
        .and_then(|command| match command {
            Command::Print(text) => Ok(text),
            Command::Race(options) => race(&options),
        });
    match output {
        Ok(text) => match std::io::stdout().write_all(text.as_bytes()) {
            // A closed pipe (`gridrace | head`) is not an error.
            Err(e) if e.kind() != ErrorKind::BrokenPipe => ExitCode::FAILURE,
            _ => ExitCode::SUCCESS,
        },
        Err(message) => {
            // Nothing useful can be done if stderr is closed too.
            let _ = writeln!(std::io::stderr(), "gridrace: {message}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(args: &[String]) -> Result<Command, String> {
    let mut o = Options {
        kind: MapKind::Rooms,
        size: (80, 40),
        seed: 1,
        pgm: None,
        thresholds: Thresholds::default(),
        start: None,
        goal: None,
        runs: 5,
        draw: Vec::new(),
        columns: 100,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .map(String::as_str)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::Print(HELP.to_string())),
            "-V" | "--version" => {
                let version = concat!("gridrace ", env!("CARGO_PKG_VERSION"), "\n");
                return Ok(Command::Print(version.to_string()));
            }
            "--map" => {
                let name = value()?;
                o.kind = MapKind::ALL
                    .into_iter()
                    .find(|k| k.name() == name)
                    .ok_or_else(|| {
                        format!("unknown map '{name}' (expected rooms, maze, scatter or caves)")
                    })?;
            }
            "--size" => {
                let (w, h) = pair::<usize>(flag, value()?, 'x', "WxH")?;
                let range = MIN_SIDE..=MAX_SIDE;
                if !range.contains(&w) || !range.contains(&h) {
                    return Err(format!(
                        "--size sides must be between {MIN_SIDE} and {MAX_SIDE}, got {w}x{h}"
                    ));
                }
                o.size = (w, h);
            }
            "--seed" => o.seed = number(flag, value()?)?,
            "--pgm" => o.pgm = Some(value()?.to_string()),
            "--occupied" => o.thresholds.occupied = number(flag, value()?)?,
            "--free" => o.thresholds.free = number(flag, value()?)?,
            "--negate" => o.thresholds.negate = true,
            "--start" => o.start = Some(cell(flag, value()?)?),
            "--goal" => o.goal = Some(cell(flag, value()?)?),
            "--runs" => {
                o.runs = number(flag, value()?)?;
                if !(1..=1000).contains(&o.runs) {
                    return Err("--runs must be between 1 and 1000".to_string());
                }
            }
            "--draw" => {
                o.draw = match value()? {
                    "dijkstra" => vec![Planner::Dijkstra],
                    "astar" => vec![Planner::AStar],
                    "greedy" => vec![Planner::Greedy],
                    "theta" => vec![Planner::ThetaStar],
                    "all" => Planner::ALL.to_vec(),
                    other => {
                        return Err(format!(
                    "unknown planner '{other}' (expected dijkstra, astar, greedy, theta or all)"
                ))
                    }
                }
            }
            "--columns" => {
                o.columns = number(flag, value()?)?;
                if o.columns == 0 {
                    return Err("--columns must be at least 1".to_string());
                }
            }
            other => return Err(format!("unknown option '{other}' (try --help)")),
        }
    }
    Ok(Command::Race(o))
}

fn number<T: std::str::FromStr>(flag: &str, text: &str) -> Result<T, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{flag}: '{text}' is not a valid number"))
}

fn pair<T: std::str::FromStr>(
    flag: &str,
    text: &str,
    separator: char,
    form: &str,
) -> Result<(T, T), String> {
    let (a, b) = text
        .split_once(separator)
        .ok_or_else(|| format!("{flag}: expected {form}, got '{text}'"))?;
    Ok((number(flag, a)?, number(flag, b)?))
}

fn cell(flag: &str, text: &str) -> Result<Cell, String> {
    let (x, y) = pair(flag, text, ',', "X,Y")?;
    Ok(Cell::new(x, y))
}

fn load(o: &Options) -> Result<(Grid, String), String> {
    match &o.pgm {
        Some(path) => {
            let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
            let grid = pgm::parse(&bytes, o.thresholds).map_err(|e| format!("{path}: {e}"))?;
            Ok((grid, path.clone()))
        }
        None => {
            let (w, h) = o.size;
            let label = format!("{} (seed {})", o.kind.name(), o.seed);
            Ok((generate(o.kind, w, h, o.seed), label))
        }
    }
}

fn race(o: &Options) -> Result<String, String> {
    let (grid, label) = load(o)?;
    for (name, given) in [("start", o.start), ("goal", o.goal)] {
        if let Some(c) = given.filter(|c| grid.is_blocked(*c)) {
            let why = if grid.contains(c) {
                "is on an obstacle or unknown cell"
            } else {
                "is outside the map"
            };
            return Err(format!(
                "{name} {},{} {why} (map is {}x{})",
                c.x,
                c.y,
                grid.width(),
                grid.height()
            ));
        }
    }
    let (start, goal) = match (o.start, o.goal) {
        (Some(start), Some(goal)) => (start, goal),
        (None, None) => pick_endpoints(&grid, &mut Rng::new(o.seed))
            .ok_or("the map has no two connected free cells")?,
        // With one end given, the other must be somewhere it can reach.
        (Some(given), None) | (None, Some(given)) => {
            let other = pick_partner(&grid, given, &mut Rng::new(o.seed)).ok_or_else(|| {
                format!("no other cell can be reached from {},{}", given.x, given.y)
            })?;
            if o.start.is_some() {
                (given, other)
            } else {
                (other, given)
            }
        }
    };

    let percent = 100.0 * grid.blocked_count() as f64 / grid.cells() as f64;
    let mut out = String::new();
    // Writing to a String cannot fail, so these results are ignored.
    let _ = writeln!(
        out,
        "{label}, {}x{} cells, {percent:.0}% blocked, {},{} -> {},{}\n",
        grid.width(),
        grid.height(),
        start.x,
        start.y,
        goal.x,
        goal.y
    );
    let _ = writeln!(out, "planner       length   expanded         time");
    let mut finished = Vec::new();
    for planner in Planner::ALL {
        let (search, time) = timed(planner, &grid, start, goal, o.runs);
        let length = match search.path_length(&grid) {
            Some(length) => format!("{length:.2}"),
            None => "no path".to_string(),
        };
        let _ = writeln!(
            out,
            "{:<10} {length:>9} {:>10} {:>9.3} ms",
            planner.name(),
            search.expanded(),
            time.as_secs_f64() * 1e3
        );
        finished.push(search);
    }
    for search in finished.iter().filter(|s| o.draw.contains(&s.planner())) {
        let _ = writeln!(out, "\n{}", search.planner().name());
        out += &term::draw(&grid, search, start, goal, o.columns);
    }
    Ok(out)
}

/// Runs a planner `runs` times and returns the search with the median time.
fn timed(p: Planner, grid: &Grid, start: Cell, goal: Cell, runs: usize) -> (Search, Duration) {
    let run = || {
        let clock = Instant::now();
        let mut search = Search::new(p, grid, start, goal);
        let status = search.run(grid);
        debug_assert_ne!(status, Status::Running);
        (search, clock.elapsed())
    };
    let (search, first) = run();
    let mut times = vec![first];
    times.extend((1..runs).map(|_| run().1));
    times.sort();
    (search, times[times.len() / 2])
}
