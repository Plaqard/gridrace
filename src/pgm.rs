//! Reader for the PGM images written by ROS `map_server` (P5, and plain P2).

use crate::grid::Grid;
use std::fmt;

/// How pixel values become occupancy. The defaults are the ones `map_server`
/// writes to its YAML files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thresholds {
    /// Occupancy above this is an obstacle.
    pub occupied: f64,
    /// Occupancy below this is free.
    pub free: f64,
    /// If set, bright pixels are obstacles rather than dark ones.
    pub negate: bool,
}

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds {
            occupied: 0.65,
            free: 0.196,
            negate: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PgmError(String);

impl fmt::Display for PgmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for PgmError {}

fn err<T>(message: impl Into<String>) -> Result<T, PgmError> {
    Err(PgmError(message.into()))
}

/// Largest side accepted.
pub const MAX_SIDE: usize = 16_384;

/// Parses a PGM into a grid. Cells between the two thresholds are unknown, and
/// unknown cells are treated as blocked.
pub fn parse(bytes: &[u8], thresholds: Thresholds) -> Result<Grid, PgmError> {
    let Thresholds {
        occupied,
        free,
        negate,
    } = thresholds;
    if !(0.0..=1.0).contains(&occupied) || !(0.0..=1.0).contains(&free) || free > occupied {
        return err("thresholds must satisfy 0 <= free <= occupied <= 1");
    }
    let binary = match bytes.get(..2) {
        Some(b"P5") => true,
        Some(b"P2") => false,
        _ => return err("not a PGM file (expected it to start with P5 or P2)"),
    };
    if bytes
        .get(2)
        .is_some_and(|b| !b.is_ascii_whitespace() && *b != b'#')
    {
        return err("not a PGM file (P5 or P2 must be followed by whitespace)");
    }
    let mut reader = Reader { bytes, at: 2 };
    let width = reader.number("width")?;
    let height = reader.number("height")?;
    let max = reader.number("maximum value")?;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return err(format!(
            "image size {width}x{height} is outside 1x1 to {MAX_SIDE}x{MAX_SIDE}"
        ));
    }
    if max == 0 || max > 65_535 {
        return err(format!("maximum value {max} is outside 1 to 65535"));
    }

    let sample = if max > 255 { 2 } else { 1 };
    let count = width * height;
    if binary {
        // Exactly one whitespace byte separates the header from the pixels.
        if !bytes.get(reader.at).is_some_and(u8::is_ascii_whitespace) {
            return err("header is not followed by pixel data");
        }
        reader.at += 1;
    }
    // Check the length before allocating anything the header asks for. Plain
    // pixels need at least one byte each.
    let have = bytes.len() - reader.at;
    let need = if binary { count * sample } else { count };
    if have < need {
        return err(format!(
            "file is truncated: {width}x{height} needs at least {need} bytes of pixels, found {have}"
        ));
    }

    let mut grid = Grid::new(width, height);
    for i in 0..count {
        let value = if !binary {
            reader.number("pixel")?
        } else if sample == 2 {
            let at = reader.at + 2 * i;
            usize::from(bytes[at]) << 8 | usize::from(bytes[at + 1])
        } else {
            usize::from(bytes[reader.at + i])
        };
        if value > max {
            return err(format!(
                "pixel {i} has value {value}, above the maximum {max}"
            ));
        }
        let bright = value as f64 / max as f64;
        let occupancy = if negate { bright } else { 1.0 - bright };
        let is_free = occupancy < free;
        grid.set(i % width, i / width, !is_free);
    }
    Ok(grid)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    /// Reads the next decimal number, skipping whitespace and `#` comments.
    fn number(&mut self, what: &str) -> Result<usize, PgmError> {
        loop {
            match self.bytes.get(self.at) {
                Some(b'#') => {
                    while self.bytes.get(self.at).is_some_and(|b| *b != b'\n') {
                        self.at += 1;
                    }
                }
                Some(b) if b.is_ascii_whitespace() => self.at += 1,
                _ => break,
            }
        }
        let begin = self.at;
        let mut value = 0usize;
        while let Some(digit) = self.bytes.get(self.at).filter(|b| b.is_ascii_digit()) {
            value = value
                .saturating_mul(10)
                .saturating_add((digit - b'0') as usize);
            self.at += 1;
        }
        if self.at > begin {
            Ok(value)
        } else if self.at >= self.bytes.len() {
            err(format!("file is truncated: missing {what}"))
        } else {
            err(format!("expected a number for {what}"))
        }
    }
}
