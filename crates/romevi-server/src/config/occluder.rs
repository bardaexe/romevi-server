// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A box that blocks sight, by name: a table of `visibility.occluders` in server.toml, or the
//! console's `occluder` line.

/// A box as an owner writes it, on the console `occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]`: the box's name,
/// centre, full sides and heading (degrees).
#[derive(Clone, Debug, PartialEq)]
pub struct OccluderLine {
    pub name: String,
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub heading: f32,
}

/// How the line is written, for its errors.
pub(crate) const USAGE: &str = "occluder <name> <x> <y> <z> <sizeX> <sizeY> <sizeZ> [heading]";

/// The words after `occluder` read as a box; the sizes are checked by the world.
pub(crate) fn parse(words: &[&str]) -> Result<OccluderLine, String> {
    let [name, numbers @ ..] = words else {
        return Err(format!("usage: {USAGE}"));
    };
    if !(6..=7).contains(&numbers.len()) {
        return Err(format!("usage: {USAGE}"));
    }
    let mut values = Vec::with_capacity(numbers.len());
    for word in numbers {
        match word.parse::<f32>() {
            Ok(value) if value.is_finite() => values.push(value),
            _ => return Err(format!("{word} is not a number; usage: {USAGE}")),
        }
    }
    Ok(OccluderLine {
        name: (*name).to_owned(),
        center: [values[0], values[1], values[2]],
        size: [values[3], values[4], values[5]],
        heading: values.get(6).copied().unwrap_or(0.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_reads_as_a_box_and_a_wrong_one_says_how_to_write_it() {
        let line = parse(&["wall", "1", "2", "3", "10", "0.5", "4"]).unwrap();
        assert_eq!(line.center, [1.0, 2.0, 3.0]);
        assert_eq!(line.size, [10.0, 0.5, 4.0]);
        assert_eq!(line.heading, 0.0);
        assert_eq!(
            parse(&["wall", "1", "2", "3", "10", "0.5", "4", "90"])
                .unwrap()
                .heading,
            90.0
        );
        assert!(parse(&["wall", "1", "2"]).unwrap_err().contains("usage"));
        assert!(
            parse(&["wall", "1", "2", "3", "x", "0.5", "4"])
                .unwrap_err()
                .contains("x is not a number")
        );
        assert!(parse(&["wall", "1", "2", "3", "inf", "0.5", "4"]).is_err());
    }
}
