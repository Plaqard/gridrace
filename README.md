# gridrace

Four path planners (Dijkstra, A*, Greedy best-first and Theta*) race each other on the same occupancy grid. It is a Rust library, a command-line tool that also reads ROS `map_server` PGM maps, and a small WebAssembly demo, with no third-party crates.

## Example

```
$ gridrace --map rooms --size 72x32 --seed 7 --draw theta
rooms (seed 7), 72x32 cells, 24% blocked, 15,30 -> 68,27

planner       length   expanded         time
Dijkstra       69.46       1681     0.059 ms
A*             69.46        593     0.111 ms
Greedy         82.77        119     0.007 ms
Theta*         66.48        609     0.084 ms

Theta*
█▀▀▀▀▀▀▀▀▀▀█▀▀▀▀▀█▀▀▀▀▀█▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀█
█          █     ▀     █        ▄      █         █           █         █
█          █     ▄     █        █      █         █           ▀      ▄  █
█▀  ▀▀▀▀▀▀▀█     █     █▄▄▄▄  ▄▄█▄▄▄▄▄▄█▀  ▀▀▀▀▀▀▀           ▄      █  █
█          ▀▀▀▀  █▀▀▀▀▀█       █       ▀         ▄▄▄▄▄  ▄▄▄▄▄█         █
█          ▄     █     █       █       ▄         █   ▄▄▄     █▄▄▄  ▄▄▄▄█
█▀  ▀▀▀▀▀▀▀█                           █         █           █         █
█          █▄▄▄  █▄▄▄▄▄█       █▀▀▀▀▀··█▄▄▄▄▄▄▄··█▄▄▄▄··▄▄▄▄▄█         █
█  ▄▄      █    ·█·····█▀▀▀▀▀  █·······█······▀·····█··••••••••···     █
█             ·········█       █·······█••••••••••••••••·····█••▀▀▀▀▀▀▀█
█▄▄▄▄▄▄▄▄▄▄█····▄█▄▄▄▄▄█       █···••••••··██·█··▄▄▄█▄▄▄▄▄▄▄▄█··•••·   █
█       █  ······█·····█▄▄▄▄▄▄▄█▄·••▄▄▄█······█··············█····•••  █
█       █ ·······█·····█······█··•·····█▀··▀▀▀█······█·······█▄▄▄▄▄▄▄• █
█       █········▀·····█······█•••·····█······█ ·····█·······█      G• █
█ ██    ▀······•••••••••••••••••·······█······█   ···█ ······█         █
█▄▄▄▄▄▄▄▄▄▄▄▄▄▄S▄█▄▄▄▄▄▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄█▄▄▄▄▄▄█▄▄▄▄▄▄█▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄▄█
```

`S` is the start, `G` the goal, `•` the path and `·` the cells that were expanded. Lengths are in cells. The times are medians of 5 runs on an Apple M4, and will differ on your machine.

## Run it

```
cargo run --release -- --map maze --seed 3 --draw all
cargo run --release -- --pgm map.pgm --start 40,60 --goal 200,90 --draw astar
cargo run --release -- --help
cargo test
```

For a PGM, `--occupied` and `--free` take the same thresholds as the map's YAML file. The YAML file itself is not read.

### Web demo

Build the module and copy it next to the page:

```
cargo build --release --lib --target wasm32-unknown-unknown && cp target/wasm32-unknown-unknown/release/gridrace.wasm web/
```

Then serve the folder, for example with `python3 -m http.server -d web`, and open http://localhost:8000. Click in any pane to move the goal.

The panes are Dijkstra (top left), A* (top right), Greedy (bottom left) and Theta* (bottom right).

What you see:

- **Bright cyan edge:** cells expanded in the last few frames. They cool to dark blue with age.
- **Faint contour lines:** every 10 cells of travel from the start.
- **Orange line:** the finished path. The runner moves at the same speed in every pane, so a shorter path is a quicker run.
- **Orange border:** the first pane to reach the goal.

What is being compared:

- Every pane expands the same number of cells on every frame. That number climbs from 3 to 36 as the round goes on, so that the floods grow at an even pace. It depends only on time.
- The race therefore shows how much each planner searches, not how long each expansion takes. Theta* does more work per cell.
- Each round tries 8 random start and goal pairs and keeps the one with the biggest detour. Nearly straight routes, which are easy for A*, Greedy and Theta*, come up less often than they would by chance.

## How it works

- **One search loop.** All four planners take the best open cell from a heap, close it and update its neighbours. Dijkstra orders by cost so far, A* by cost plus octile distance to the goal, and Greedy by octile distance alone.
- **Theta\*** also lets a cell skip its parent and connect straight to its grandparent if nothing blocks the line between them. This gives paths at any angle.
- **Steppable.** `Search::step(&grid, n)` expands up to `n` cells and returns, so the same code drives both the animation and the timed runs.
- **No corner cutting.** A diagonal move needs both cells beside it to be free. The line-of-sight test applies the same rule.
- **Demo drawing** is plain Rust writing to a 960x640 pixel buffer, with no canvas or GPU calls. The glow is a small light map, one value per cell, that is blurred and scaled up.
- **Maps** (rooms, maze, scatter and caves) come from a seeded PCG32 generator, so a seed always gives the same map.

The tests check A* against Dijkstra on 600 random maps, Dijkstra against a separate Bellman-Ford, line of sight along every path, and the PGM reader on damaged files. They also check that no pane of the demo changes brightness abruptly.

## Limits

- The robot is a single point. There is no footprint or obstacle inflation, so paths touch walls.
- Unknown cells in a PGM count as obstacles.
- Theta* paths are usually shorter than A* paths, but they are not guaranteed to be the shortest possible.
- Terminal drawings of large maps are shrunk, and narrow gaps can look closed.
- The grid is static. Nothing replans when the map changes.

## License

MIT. See [LICENSE](LICENSE).

Built with Claude Code.
