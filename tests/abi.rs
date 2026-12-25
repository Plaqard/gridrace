//! Drives the exported functions natively. Each test runs on its own thread,
//! so each gets its own demo.

use gridrace::demo::Demo;
use gridrace::rng::Rng;
use gridrace::wasm::*;

fn frame() -> Vec<u8> {
    let len = (width() * height() * 4) as usize;
    // SAFETY: frame_ptr points at a live buffer of width * height * 4 bytes,
    // and nothing else on this thread touches it while it is copied.
    unsafe { std::slice::from_raw_parts(frame_ptr(), len) }.to_vec()
}

#[test]
fn works_without_init() {
    tick();
    assert_eq!((width(), height()), (960, 640));
    assert!(frame().chunks(4).all(|p| p[3] == 255));
    assert!(stat(0) > 0.0);
}

#[test]
fn survives_random_input() {
    init(5);
    let address = frame_ptr();
    let mut rng = Rng::new(1);
    let extremes = [i32::MIN, -1, 0, 3, 4, 479, 480, 639, 640, 960, i32::MAX];
    for i in 0..3000 {
        tick();
        if rng.chance(5) {
            let (x, y) = (extremes[rng.below(11)], extremes[rng.below(11)]);
            pointer(x, y, rng.next_u32() % 3);
        }
        if rng.chance(3) {
            let (x, y) = (rng.below(960) as i32, rng.below(640) as i32);
            pointer(x, y, 1);
            pointer(x, y, 0);
        }
        if i % 400 == 0 {
            action(0);
            action(rng.next_u32());
        }
        assert!((0..8).all(|id| stat(id).is_finite()));
        assert_eq!(stat(8 + rng.next_u32() % 1000), 0.0);
    }
    init(6);
    assert_eq!(address, frame_ptr());
}

#[test]
fn same_seed_same_frames() {
    let run = |seed| {
        init(seed);
        for _ in 0..400 {
            tick();
        }
        frame()
    };
    let first = run(11);
    assert!(first == run(11));
    assert!(first != run(12));
}

#[test]
fn a_race_finishes_then_restarts() {
    for seed in 0..5 {
        let mut demo = Demo::new(seed);
        for round in 0..2 {
            let mut done_at = None;
            let mut restarted = false;
            for t in 0..1500 {
                demo.tick();
                let lengths: Vec<f32> = (4..8).map(|id| demo.stat(id)).collect();
                if lengths.iter().all(|l| *l > 0.0) {
                    done_at.get_or_insert(t);
                    assert!((lengths[0] - lengths[1]).abs() < 1e-3);
                    assert!(lengths[2] >= lengths[1] - 1e-3);
                } else if let Some(done) = done_at {
                    assert!((150..260).contains(&(t - done)), "{}", t - done);
                    restarted = true;
                    break;
                }
            }
            assert!(restarted, "seed {seed}, round {round}");
        }
    }
}

#[test]
fn every_pane_expands_at_the_same_rate() {
    let mut demo = Demo::new(4);
    let mut running = [true; 4];
    for _ in 0..200 {
        demo.tick();
        for (id, run) in running.iter_mut().enumerate() {
            *run &= demo.stat(id as u32 + 4) == 0.0;
        }
        let counts: Vec<f32> = (0..4)
            .filter(|id| running[*id as usize])
            .map(|id| demo.stat(id))
            .collect();
        assert!(counts.windows(2).all(|c| c[0] == c[1]), "{counts:?}");
    }
}

#[test]
fn clicking_the_same_spot_in_any_pane_sets_the_same_goal() {
    let mut goals = Vec::new();
    for (ox, oy) in [(4, 4), (484, 4), (4, 324), (484, 324)] {
        let mut demo = Demo::new(3);
        demo.tick();
        demo.pointer(ox + 60 * 4 + 1, oy + 40 * 4 + 1, true);
        assert!(!demo.grid().is_blocked(demo.goal()));
        assert_ne!(demo.goal(), demo.start());
        goals.push(demo.goal());
    }
    assert!(goals.iter().all(|g| *g == goals[0]));
    assert!((goals[0].x - 60).abs() <= 8 && (goals[0].y - 40).abs() <= 8);
}

#[test]
fn holding_still_does_not_restart_and_gutter_clicks_do_nothing() {
    let mut demo = Demo::new(3);
    let goal = demo.goal();
    demo.pointer(480, 320, true);
    assert_eq!(demo.goal(), goal);
    let mut last = 0.0;
    for _ in 0..10 {
        demo.pointer(200, 200, true);
        demo.tick();
        assert!(demo.stat(0) > last);
        last = demo.stat(0);
    }
}

/// Guards against flashing: no pane may change brightness quickly, including
/// when the map changes or the goal is clicked.
#[test]
fn brightness_changes_slowly() {
    let brightness = |demo: &Demo| {
        let mut sums = [0u64; 4];
        for (i, p) in demo.frame().iter().enumerate() {
            let pane = (i / 960 / 320) * 2 + i % 960 / 480;
            sums[pane] += p.to_le_bytes()[..3]
                .iter()
                .map(|c| u64::from(*c))
                .sum::<u64>();
        }
        sums.map(|s| s as f64 / (480.0 * 320.0 * 3.0))
    };
    let mut demo = Demo::new(8);
    let mut before = brightness(&demo);
    for t in 0..1500 {
        if t % 600 == 599 {
            demo.pointer(300, 200, true);
            demo.pointer(0, 0, false);
        }
        if t == 1000 {
            demo.new_map();
        }
        demo.tick();
        let after = brightness(&demo);
        for (a, b) in after.iter().zip(before) {
            assert!((a - b).abs() < 5.0, "tick {t}: {b:.1} to {a:.1}");
        }
        before = after;
    }
}
