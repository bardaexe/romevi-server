// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A sphere of the map where none of the game's street events starts, by name: a table of
//! `world_events.free_zones` in server.toml, or the console's `add_world_event_free_zone` line.
use super::{
    keys::{CENTER, EVENT_ZONE_KEYS, RADIUS},
    problems::Spot,
    statement::Says,
    typed,
    values::valid_variable_name,
    walk::{Entry, Walk, entries, meant},
};
use toml::de::DeValue;

/// The most zones a server keeps.
pub(crate) const MAX_EVENT_ZONES: usize = 256;
/// The radius a zone may have, in metres.
pub const MIN_RADIUS: f32 = 1.0;
pub const MAX_RADIUS: f32 = 10_000.0;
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
    /// A zone, once its name, its middle and its radius are ones a zone may have; else why not.
    pub(crate) fn new(name: &str, centre: [f32; 3], radius: f32) -> Result<Self, String> {
        if !valid_variable_name(name) {
            return Err(format!(
                "`{name}` is no name for a zone: use letters, digits, `_`, `-`, `.` and `:`"
            ));
        }
        if let Some(wrong) = centre.iter().find(|value| value.abs() > MAX_COORDINATE) {
            return Err(format!(
                "`{wrong}` is no coordinate: a number from -{MAX_COORDINATE} to {MAX_COORDINATE}"
            ));
        }
        if !(MIN_RADIUS..=MAX_RADIUS).contains(&radius) {
            return Err(format!(
                "the radius must be {MIN_RADIUS} to {MAX_RADIUS} metres"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            centre,
            radius,
        })
    }

    /// The zone of a console line's words after the command: `name x y z radius`.
    pub(crate) fn parse<Word: AsRef<str>>(words: &[Word]) -> Result<Self, String> {
        let [name, x, y, z, radius] = words else {
            return Err("add_world_event_free_zone takes a name, x, y, z and a radius".into());
        };
        let mut centre = [0.0; 3];
        for (axis, word) in centre.iter_mut().zip([x, y, z]) {
            *axis = number(word.as_ref())?;
        }
        Self::new(name.as_ref(), centre, number(radius.as_ref())?)
    }
}

/// A finite number.
fn number(word: &str) -> Result<f32, String> {
    let read = word.trim().parse().ok();
    read.filter(|value: &f32| value.is_finite())
        .ok_or_else(|| format!("`{word}` is no number"))
}

impl Walk<'_> {
    /// `[world_events.free_zones.<name>]`: a zone free of the game's street events.
    pub(super) fn event_zone(&mut self, entry: &Entry<'_, '_>) {
        let name = entry.0.get_ref().as_ref();
        let spot = self.spot(entry);
        let DeValue::Table(table) = entry.1.get_ref() else {
            let message = format!(
                "a zone is a table of its own: [world_events.free_zones.{name}], with center and radius"
            );
            return self.problems.add(&spot, message);
        };
        let (mut centre, mut radius) = (None, None);
        let mut missing = EVENT_ZONE_KEYS.to_vec();
        for entry in entries(table) {
            missing.retain(|needed| *needed != entry.0.get_ref().as_ref());
            if let Err((spot, why)) = self.event_zone_key((&mut centre, &mut radius), &entry) {
                self.problems.add(&spot, why);
            }
        }
        if !missing.is_empty() {
            let message = format!("the zone {name} needs {} too", missing.join(" and "));
            return self.problems.add(&spot, message);
        }
        // One of a wrong kind is a problem already.
        if let (Some(centre), Some(radius)) = (centre, radius) {
            match EventZone::new(name, centre, radius) {
                Ok(zone) => self.say(spot, Says::EventZone(zone)),
                Err(why) => self.problems.add(&spot, why),
            }
        }
    }

    /// One key of a zone's table, put into its `centre` or its `radius`.
    fn event_zone_key(
        &self,
        (centre, radius): (&mut Option<[f32; 3]>, &mut Option<f32>),
        entry: &Entry<'_, '_>,
    ) -> Result<(), (Spot, String)> {
        let key = entry.0.get_ref().as_ref();
        let value = entry.1.get_ref();
        let (read, wanted) = match key {
            CENTER => {
                *centre = typed::numbers(value);
                (centre.is_some(), "three numbers, [x, y, z], in metres")
            }
            RADIUS => {
                *radius = typed::number(value).map(|radius| radius as f32);
                (radius.is_some(), "a number of metres")
            }
            _ => {
                let meant = meant(key, EVENT_ZONE_KEYS.map(str::to_owned));
                return Err((self.spot(entry), format!("a zone has no key {key}{meant}")));
            }
        };
        if read {
            Ok(())
        } else {
            Err((self.at(entry.1), format!("a zone's {key} takes {wanted}")))
        }
    }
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
            ("spawn here 2 3 4", "`here` is no number"),
            ("spawn NaN 2 3 4", "`NaN` is no number"),
            ("spawn 30001 2 3 4", "`30001` is no coordinate"),
            ("spawn 1 2 3 0.5", "the radius must be 1 to 10000 metres"),
            ("spawn 1 2 3 10001", "the radius must be 1 to 10000 metres"),
            ("spawn 1 2 3 inf", "`inf` is no number"),
        ] {
            let error = parse(line).unwrap_err();
            assert!(error.contains(why), "{line}: {error}");
        }
    }
}
