use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_gridrace"))
        .args(args)
        .output()
        .expect("binary runs")
}

fn stdout(args: &[&str]) -> String {
    let out = run(args);
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap()
}

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn help_and_version() {
    assert!(stdout(&["--help"]).contains("USAGE"));
    assert!(stdout(&["-V"]).starts_with("gridrace "));
}

#[test]
fn table_and_drawing() {
    for map in ["rooms", "maze", "scatter", "caves"] {
        let text = stdout(&["--map", map, "--seed", "2", "--runs", "1", "--draw", "all"]);
        for name in ["Dijkstra", "A*", "Greedy", "Theta*"] {
            assert_eq!(text.lines().filter(|l| l.trim() == name).count(), 1);
        }
        assert!(text.contains('•') && text.contains('S') && text.contains('G'));
    }
    let narrow = stdout(&["--size", "300x100", "--draw", "astar", "--columns", "60"]);
    let drawing = narrow.lines().skip_while(|l| *l != "A*").skip(1);
    assert!(drawing.map(|l| l.chars().count()).all(|n| n == 60));
}

#[test]
fn loads_a_pgm() {
    // A 5x3 map whose middle column is a wall.
    let mut bytes = b"P5\n5 3\n255\n".to_vec();
    bytes.extend([254, 254, 0, 254, 254].repeat(3));
    let path = temp_file("wall.pgm", &bytes);
    let path = path.to_str().unwrap();
    let text = stdout(&["--pgm", path, "--start", "0,0", "--goal", "4,2"]);
    assert_eq!(text.matches("no path").count(), 4);
    let text = stdout(&["--pgm", path, "--start", "0,0", "--goal", "1,2"]);
    assert!(text.contains("2.41"), "{text}");
}

#[test]
fn a_single_given_end_gets_a_reachable_partner() {
    // The two cells on the left are cut off from the larger region.
    let path = temp_file("split.pgm", b"P2 7 1 1 1 1 0 1 1 1 1");
    let path = path.to_str().unwrap();
    for seed in 0..20 {
        let seed = seed.to_string();
        let base = ["--pgm", path, "--runs", "1", "--seed", &seed];
        let start = stdout(&[&base[..], &["--start", "0,0"]].concat());
        assert!(start.contains("0,0 -> 1,0"), "{start}");
        let goal = stdout(&[&base[..], &["--goal", "0,0"]].concat());
        assert!(goal.contains("1,0 -> 0,0"), "{goal}");
    }
}

#[test]
fn bad_input_is_a_clean_error() {
    let truncated = temp_file("short.pgm", b"P5\n50 50\n255\n\0\0");
    let solid = temp_file("solid.pgm", b"P5\n2 2\n255\n\0\0\0\0");
    let single = temp_file("single.pgm", b"P2 1 1 1 1");
    let single = single.to_str().unwrap();
    let cases: &[(&[&str], &str)] = &[
        (&["--nope"], "unknown option"),
        (&["--seed"], "needs a value"),
        (&["--seed", "abc"], "not a valid number"),
        (&["--map", "swamp"], "unknown map"),
        (&["--draw", "rrt"], "unknown planner"),
        (&["--size", "80"], "expected WxH"),
        (&["--size", "2x2"], "between"),
        (&["--size", "99999x20"], "between"),
        (&["--runs", "0"], "--runs"),
        (&["--columns", "0"], "--columns"),
        (&["--start", "5"], "expected X,Y"),
        (&["--start", "0,0"], "obstacle"),
        (&["--goal", "-4,999"], "outside"),
        (&["--pgm", "/no/such/file.pgm"], "cannot read"),
        (&["--pgm", truncated.to_str().unwrap()], "truncated"),
        (&["--pgm", single], "no two connected free cells"),
        (&["--pgm", single, "--goal", "0,0"], "no other cell"),
        (
            &["--pgm", solid.to_str().unwrap()],
            "no two connected free cells",
        ),
    ];
    for (args, expected) in cases {
        let out = run(args);
        let message = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {message}");
        assert!(message.contains(expected), "{args:?}: {message}");
        assert!(out.stdout.is_empty());
    }
}
