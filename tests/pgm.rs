use gridrace::pgm::{parse, Thresholds};
use gridrace::Cell;

fn blocked(bytes: &[u8]) -> Vec<bool> {
    let grid = parse(bytes, Thresholds::default()).unwrap();
    let (w, h) = (grid.width() as i32, grid.height() as i32);
    (0..w * h)
        .map(|i| grid.is_blocked(Cell::new(i % w, i / w)))
        .collect()
}

fn error(bytes: &[u8]) -> String {
    parse(bytes, Thresholds::default()).unwrap_err().to_string()
}

#[test]
fn map_server_values() {
    // map_server writes 254 for free, 205 for unknown and 0 for occupied.
    let file = b"P5\n# CREATOR: map_saver 0.050 m/pix\n3 2\n255\n\xfe\xcd\x00\x00\xfe\xfe";
    assert_eq!(blocked(file), [false, true, true, true, false, false]);
}

#[test]
fn comments_anywhere_in_the_header() {
    let file = b"P5 # one\n#two\n 2#three\n# 9 9\n1\n#four\n255\n\xfe\x00";
    assert_eq!(blocked(file), [false, true]);
}

#[test]
fn pixels_that_look_like_whitespace_or_comments_are_kept() {
    // Only one byte is skipped after the header: '\n' and '#' are pixels here.
    assert_eq!(blocked(b"P5 3 1 255\n\n#\xff"), [true, true, false]);
}

#[test]
fn plain_and_sixteen_bit() {
    assert_eq!(
        blocked(b"P2\n2 2\n# c\n10\n10 0\n5 10"),
        [false, true, true, false]
    );
    assert_eq!(blocked(b"P5 2 1 65535\n\xff\xff\x00\xff"), [false, true]);
}

#[test]
fn thresholds_and_negate() {
    let file = b"P5 3 1 100\n\x64\x32\x00";
    let count = |t| parse(file, t).unwrap().blocked_count();
    let base = Thresholds::default();
    assert_eq!(count(base), 2);
    assert_eq!(count(Thresholds { free: 0.6, ..base }), 1);
    let negated = parse(
        file,
        Thresholds {
            negate: true,
            ..base
        },
    )
    .unwrap();
    assert!(negated.is_blocked(Cell::new(0, 0)) && !negated.is_blocked(Cell::new(2, 0)));
    for bad in [
        Thresholds { free: 0.9, ..base },
        Thresholds {
            occupied: 2.0,
            ..base
        },
        Thresholds {
            free: f64::NAN,
            ..base
        },
    ] {
        assert!(parse(file, bad).is_err());
    }
}

#[test]
fn bad_files_give_errors() {
    assert!(error(b"").contains("not a PGM"));
    assert!(error(b"P6 1 1 255\n\0\0\0").contains("not a PGM"));
    assert!(error(b"P51 1 255\na").contains("not a PGM"));
    assert!(error(b"P5").contains("missing width"));
    assert!(error(b"P5 3").contains("missing height"));
    assert!(error(b"P5 3 x 255\n").contains("expected a number"));
    assert!(error(b"P5 3 -3 255\n").contains("expected a number"));
    assert!(error(b"P5 0 3 255\n").contains("size"));
    assert!(error(b"P5 99999999999999999999999 3 255\n").contains("size"));
    assert!(error(b"P5 16000 16000 255\n\0").contains("truncated"));
    assert!(error(b"P5 1 1 0\n\0").contains("maximum"));
    assert!(error(b"P5 1 1 9\n\x0a").contains("above the maximum"));
    assert!(error(b"P2 2 2 9\n1 2 3  ").contains("truncated"));
}

#[test]
fn every_truncation_is_an_error() {
    let file = b"P5\n# c\n4 3\n255\n\xfe\xfe\xfe\xfe\0\0\0\0\xcd\xcd\xcd\xcd";
    assert!(parse(file, Thresholds::default()).is_ok());
    for end in 0..file.len() {
        assert!(parse(&file[..end], Thresholds::default()).is_err(), "{end}");
    }
}
