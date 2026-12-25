# gridrace

Four path planners (Dijkstra, A*, Greedy best-first and Theta*) race each other on the same occupancy grid. It is a Rust library, a command-line tool that also reads ROS `map_server` PGM maps, and a small WebAssembly demo, with no third-party crates.

## Example

```
$ gridrace --map rooms --size 72x32 --seed 6 --draw theta
rooms (seed 6), 72x32 cells, 23% blocked, 22,15 -> 70,11

planner       length   expanded         time
Dijkstra       59.11       1628     0.180 ms
A*             59.11        426     0.029 ms
Greedy         67.21        134     0.008 ms
Theta*         55.80        429     0.063 ms

Theta*
█▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀█
█    █   ▄        █      █         █    ······•••••··········█         █
█    ▀   █        █      █  ▀▀  ···█ ·····••••··█ •••········█         █
█        █        █▄  ▄▄▄█▄▄▄··▄▄▄▄█····•••·····█▄▄▄▄••▄▄▄▄▄▄█▄▄▄▄  ▄▄▄█
█        █▄▄▄▄▄  ▄█  ····█·········█••••········█     •••••••••        █
█▀▀▀▀▀  ▀█          ·····█·▄······•••···········█            ▄••••••••G█
█        █        █······█·█·██·••·█············█            █         █
█        █ ▄▄     █···S••█···••••··█············█            █         █
█        █ ██     █·····••••••·····█▀▀▀▀▀▀▀····▀▀▀▀▀█▀▀▀▀▀▀▀▀█▀▀▀▀▀▀▀▀▀█
█▄▄▄▄▄▄▄▄█  ▄▄▄▄  █▄▄▄▄▄▄█▄▄▄▄▄▄▄▄▄█      ▄··▄▄·····█    ▄▄  ▀  ▄▄     █
█             █            █       █      █  ▀▀ ····█        ▄  ▀▀     █
█                          ▀              █         █▄  ▄▄▄▄▄█▄▄▄▄▄  ▄▄█
█             █            ▄   ▀▀▀ █▀▀▀▀▀▀▀▀▀▀  ▀▀▀▀█        █         █
█             █            █       █ ▄▄     ▄       ▀        █         █
█             █            █       █        █       ▄        █         █
█▄▄▄▄▄▄▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄▄▄▄▄█▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄█▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄█▄▄▄▄▄▄▄▄▄█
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

The panes are Dijkstra (top left), A* (top right), Greedy (bottom left) and Theta* (bottom right). Every pane expands 6 cells per frame, so the race compares how much each planner searches, not how long each expansion takes.

## How it works

- **One search loop.** All four planners take the best open cell from a heap, close it and update its neighbours. Dijkstra orders by cost so far, A* by cost plus octile distance to the goal, and Greedy by octile distance alone.
- **Theta\*** also lets a cell skip its parent and connect straight to its grandparent if nothing blocks the line between them. This gives paths at any angle.
- **Steppable.** `Search::step(&grid, n)` expands up to `n` cells and returns, so the same code drives both the animation and the timed runs.
- **No corner cutting.** A diagonal move needs both cells beside it to be free. The line-of-sight test applies the same rule.
- **Maps** come from a seeded PCG32 generator, so a seed always gives the same map.

The tests check A* against Dijkstra on 600 random maps, Dijkstra against a separate Bellman-Ford, line of sight along every path, and the PGM reader on damaged files.

## Limits

- The robot is a single point. There is no footprint or obstacle inflation, so paths touch walls.
- Unknown cells in a PGM count as obstacles.
- Theta* paths are usually shorter than A* paths, but they are not guaranteed to be the shortest possible.
- Terminal drawings of large maps are shrunk, and narrow gaps can look closed.
- The grid is static. Nothing replans when the map changes.

## License

MIT. See [LICENSE](LICENSE).

Built with Claude Code.
