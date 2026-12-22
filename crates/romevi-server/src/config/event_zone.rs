// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `add_world_event_free_zone name x y z radius`: a sphere of the map where none of the game's
//! street events starts.
use super::values::valid_variable_name;

/// The most zones a server keeps.
pub(crate) const MAX_EVENT_ZONES: usize = 256;
/// The radius a zone may have, in metres.
const MIN_RADIUS: f32 = 1.0;
const MAX_RADIUS: f32 = 10_000.0;
/// How far from the map's middle a zone may be, on each axis, in metres.
const MAX_COORDINATE: f32 = 30_000.0;

/// One zone.
#[derive(Clone, Debug, PartialEq)]
pub struct EventZone {
    pub name: String,
    pub centre: [f32; 3],
    /// In metres.
    pub radius: f32,
}

impl EventZone {
    /// The zone of a line's words after the command: `name x y z radius`.
    pub(crate) fn parse<Word: AsRef<str>>(words: &[Word]) -> Result<Self, String> {
        let [name, x, y, z, radius] = words else {
            return Err("add_world_event_free_zone takes a name, x, y, z and a radius".into());
        };
        let name = name.as_ref();
        if !valid_variable_name(name) {
            return Err(format!(
                "`{name}` is no name for a zone: use letters, digits, `_`, `-`, `.` and `:`"
            ));
        }
        let mut centre = [0.0; 3];
        for (axis, word) in centre.iter_mut().zip([x, y, z]) {
            *axis = number(word.as_ref())
                .filter(|value| value.abs() <= MAX_COORDINATE)
                .ok_or_else(|| {
                    format!(
                        "`{}` is no coordinate: a number from -{MAX_COORDINATE} to {MAX_COORDINATE}",
                        word.as_ref()
                    )
                })?;
        }
        let radius = number(radius.as_ref())
            .filter(|value| (MIN_RADIUS..=MAX_RADIUS).contains(value))
            .ok_or_else(|| format!("the radius must be {MIN_RADIUS} to {MAX_RADIUS} metres"))?;
        Ok(Self {
            name: name.to_owned(),
            centre,
            radius,
        })
    }
}

/// A finite number.
fn number(word: &str) -> Option<f32> {
    word.trim()
        .parse()
        .ok()
        .filter(|value: &f32| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<EventZone, String> {
        EventZone::parse(&line.split_whitespace().collect::<Vec<_>>())
    }

    #[test]
    fn a_zone_is_a_name_a_place_and_a_radius() {
        assert_eq!(
            parse("spawn 10 -20.5 3 150"),
            Ok(EventZone {
                name: "spawn".into(),
                centre: [10.0, -20.5, 3.0],
                radius: 150.0,
            })
        );
        assert!(parse("edge 30000 -30000 0 10000").is_ok());
        assert!(parse("small 0 0 0 1").is_ok());
    }

    #[test]
    fn what_is_no_zone_is_refused_and_says_why() {
        for (line, why) in [
            ("spawn 10 20 3", "takes a name, x, y, z and a radius"),
            ("spawn 1 2 3 4 5", "takes a name, x, y, z and a radius"),
            ("sp;awn 1 2 3 4", "is no name for a zone"),
            ("spawn here 2 3 4", "`here` is no coordinate"),
            ("spawn NaN 2 3 4", "`NaN` is no coordinate"),
            ("spawn 30001 2 3 4", "`30001` is no coordinate"),
            ("spawn 1 2 3 0.5", "the radius must be 1 to 10000 metres"),
            ("spawn 1 2 3 10001", "the radius must be 1 to 10000 metres"),
            ("spawn 1 2 3 inf", "the radius must be 1 to 10000 metres"),
        ] {
            let error = parse(line).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
        }
    }
}
