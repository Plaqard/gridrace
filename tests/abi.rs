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
    assert_eq!((width(), height()), (480, 320));
    assert!(frame().chunks(4).all(|p| p[3] == 255));
    assert!(stat(0) > 0.0);
}

#[test]
fn survives_random_input() {
    init(5);
    let address = frame_ptr();
    let mut rng = Rng::new(1);
    let extremes = [i32::MIN, -1, 0, 1, 239, 240, 319, 320, 479, 480, i32::MAX];
    for i in 0..6000 {
        tick();
        if rng.chance(5) {
            let (x, y) = (extremes[rng.below(11)], extremes[rng.below(11)]);
            pointer(x, y, rng.next_u32() % 3);
        }
        if rng.chance(3) {
            let (x, y) = (rng.below(480) as i32, rng.below(320) as i32);
            pointer(x, y, 1);
            pointer(x, y, 0);
        }
        if i % 700 == 0 {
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
    for seed in 0..12 {
        let mut demo = Demo::new(seed);
        let ends = (demo.start(), demo.goal());
        assert_eq!(demo.stat(4), 0.0);
        let mut done_at = None;
        let mut restarted = false;
        for t in 0..1000 {
            demo.tick();
            if done_at.is_none() && (4..8).all(|id| demo.stat(id) > 0.0) {
                done_at = Some(t);
                assert!((demo.stat(4) - demo.stat(5)).abs() < 1e-3);
                assert!(demo.stat(6) >= demo.stat(5) - 1e-3);
            }
            if (demo.start(), demo.goal()) != ends {
                let waited = t - done_at.expect("restarted before finishing");
                assert!((120..200).contains(&waited), "{waited}");
                restarted = true;
                break;
            }
        }
        assert!(restarted, "seed {seed}");
    }
}

#[test]
fn clicking_the_same_spot_in_any_pane_sets_the_same_goal() {
    let mut goals = Vec::new();
    for (ox, oy) in [(2, 2), (242, 2), (2, 162), (242, 162)] {
        let mut demo = Demo::new(3);
        demo.tick();
        demo.pointer(ox + 30 * 4 + 1, oy + 20 * 4 + 1, true);
        assert!(!demo.grid().is_blocked(demo.goal()));
        assert_ne!(demo.goal(), demo.start());
        goals.push(demo.goal());
    }
    assert!(goals.iter().all(|g| *g == goals[0]));
    assert!((goals[0].x - 30).abs() <= 4 && (goals[0].y - 20).abs() <= 4);
}

#[test]
fn holding_still_does_not_restart_and_gutter_clicks_do_nothing() {
    let mut demo = Demo::new(3);
    let goal = demo.goal();
    demo.pointer(240, 160, true);
    assert_eq!(demo.goal(), goal);
    for _ in 0..10 {
        demo.pointer(100, 100, true);
        demo.tick();
    }
    assert_eq!(demo.stat(0), 60.0);
}
