// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The shared streets without a second game. A bot near a real player writes down what the server
//! shows it of the people and cars of that player's streets ([`Recording`]); another bot plays the file
//! back ([`Streets`]): it proposes them as a game proposes its own population and reports their movement
//! as it was. So one real game sees another game's streets, the same ones each time.
//!
//! The file has a JSON line for each view: `{"t":milliseconds,"e":[entity,...]}`, and for looks once
//! they are known `{"looks":[[id,outfit,dirt],...]}`.

use romevi_session::entity::{Body, EntityId, Kind, PackedBody, Report, Shared};
use romevi_session::packet::{
    Ambient, Appearance, MAX_APPEARANCES, MAX_STREET_PROPOSALS, ToServer,
};
use romevi_session::{Order, Update};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// A proposal not answered is made again after this, and one refused as well.
const PROPOSE_AGAIN: Duration = Duration::from_secs(5);

/// One of the streets' own in a view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    id: u32,
    kind: u8,
    model: u64,
    position: [f32; 3],
    rotation: [f32; 3],
    velocity: [f32; 3],
    engine: f32,
    body: f32,
    flags: u16,
    /// The vehicle and seat of a ped that rides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seat: Option<(u32, i8)>,
}

/// How one looks: its id, outfit and dirt.
type Look = (u32, u32, Option<f32>);

#[derive(Debug, Default, Serialize, Deserialize)]
struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    t: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    e: Vec<Seen>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    looks: Vec<Look>,
}

fn seen(entities: &[Shared], shared: &Shared) -> Seen {
    let number = EntityId::get;
    let seat = (shared.kind == Kind::Ped)
        .then(|| Shared::seat_of_ped(entities, shared.id))
        .flatten();
    Seen {
        id: number(shared.id),
        kind: shared.kind.code(),
        model: shared.model,
        position: shared.body.position,
        rotation: shared.body.rotation,
        velocity: shared.body.velocity,
        engine: shared.body.engine,
        body: shared.body.body,
        flags: shared.body.flags,
        seat: seat.map(|(vehicle, place)| (number(vehicle), place)),
    }
}

/// What a bot writes down of the streets around it.
#[derive(Debug, Default)]
pub struct Recording {
    asked: BTreeSet<u32>,
}

impl Recording {
    /// The line for `view` at `now`, and the looks to ask the server for.
    pub fn view(&mut self, view: &Update, now: Duration) -> (String, Option<ToServer>) {
        let line = Line {
            t: Some(now.as_millis() as u64),
            e: view
                .entities
                .iter()
                .filter(|shared| shared.street && shared.simulator.is_some())
                .map(|shared| seen(&view.entities, shared))
                .collect(),
            looks: Vec::new(),
        };
        let new: Vec<u32> = line
            .e
            .iter()
            .map(|seen| seen.id)
            .filter(|id| !self.asked.contains(id))
            .take(MAX_APPEARANCES)
            .collect();
        self.asked.extend(&new);
        let ask = (!new.is_empty()).then_some(ToServer::Appearance { entities: new });
        (json(&line), ask)
    }

    /// The line for looks the server told in `order`, if it did.
    pub fn heard(&self, order: &Order) -> Option<String> {
        let Order::Appearances(told) = order else {
            return None;
        };
        Some(json(&Line {
            looks: told.looks.clone(),
            ..Line::default()
        }))
    }
}

fn json(line: &Line) -> String {
    serde_json::to_string(line).unwrap_or_default()
}

/// A recording played back as this bot's own streets, once; then everything stays where it was.
#[derive(Debug, Default)]
pub struct Streets {
    views: Vec<(Duration, BTreeMap<u32, Seen>)>,
    looks: BTreeMap<u32, (u32, Option<f32>)>,
    /// The server's ids of the recorded ones it took.
    taken: BTreeMap<u32, EntityId>,
    proposed: BTreeMap<u32, Duration>,
    since: Option<Duration>,
    refused: u32,
}

impl Streets {
    /// A recording's text; the line that is not one of its own is named.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut streets = Self::default();
        for (index, text) in text
            .lines()
            .enumerate()
            .filter(|(_, text)| !text.is_empty())
        {
            let line: Line = serde_json::from_str(text)
                .map_err(|error| format!("line {}: {error}", index + 1))?;
            for (id, outfit, dirt) in line.looks {
                streets.looks.insert(id, (outfit, dirt));
            }
            if let Some(at) = line.t {
                let all = line.e.into_iter().map(|seen| (seen.id, seen)).collect();
                streets.views.push((Duration::from_millis(at), all));
            }
        }
        let Some(first) = streets.views.first().map(|(at, _)| *at) else {
            return Err("no view in it".into());
        };
        for (at, _) in &mut streets.views {
            *at = at.saturating_sub(first);
        }
        Ok(streets)
    }

    /// How many the server took, and how many proposals it refused.
    pub fn count(&self) -> (usize, u32) {
        (self.taken.len(), self.refused)
    }

    /// The server's answer to proposals.
    pub fn heard(&mut self, order: &Order) {
        if let Order::StreetAnswer(answer) = order {
            for (reference, entity) in &answer.accepted {
                if let Some(id) = EntityId::new(u64::from(*entity)) {
                    self.taken.insert(*reference, id);
                }
            }
            self.refused = self.refused.saturating_add(answer.refused.len() as u32);
        }
    }

    /// One step at `now`, with the newest `view`: what to propose, and the reports of what this bot
    /// simulates.
    pub fn step(&mut self, now: Duration, view: Option<&Update>) -> (Vec<ToServer>, Vec<Report>) {
        let elapsed = now.saturating_sub(*self.since.get_or_insert(now));
        let at = self.views.partition_point(|(at, _)| *at <= elapsed);
        let Some((_, all)) = at.checked_sub(1).and_then(|at| self.views.get(at)) else {
            return (Vec::new(), Vec::new());
        };
        let due = |id: &u32| {
            !self.taken.contains_key(id)
                && self
                    .proposed
                    .get(id)
                    .is_none_or(|since| now.saturating_sub(*since) >= PROPOSE_AGAIN)
        };
        // Cars with who sits in them, then who walks: someone in a car is proposed with it only.
        let mut proposals: Vec<&Seen> = Vec::new();
        for car in all
            .values()
            .filter(|seen| seen.kind == Kind::Vehicle.code())
        {
            if !due(&car.id) {
                continue;
            }
            let riders = all
                .values()
                .filter(|seen| seen.seat.is_some_and(|(vehicle, _)| vehicle == car.id));
            let group: Vec<&Seen> = std::iter::once(car).chain(riders).collect();
            if proposals.len() + group.len() <= MAX_STREET_PROPOSALS {
                proposals.extend(group);
            }
        }
        for walker in all
            .values()
            .filter(|seen| seen.kind == Kind::Ped.code() && seen.seat.is_none())
        {
            if proposals.len() < MAX_STREET_PROPOSALS && due(&walker.id) {
                proposals.push(walker);
            }
        }
        let entities: Vec<Ambient> = proposals.iter().map(|seen| self.ambient(seen)).collect();
        for seen in &entities {
            self.proposed.insert(seen.reference, now);
        }
        let send = (!entities.is_empty()).then_some(ToServer::Street { entities });
        let reports = all
            .values()
            .filter_map(|seen| report(seen, *self.taken.get(&seen.id)?, view?))
            .collect();
        (send.into_iter().collect(), reports)
    }

    fn ambient(&self, seen: &Seen) -> Ambient {
        let (outfit, dirt) = self.looks.get(&seen.id).copied().unwrap_or_default();
        Ambient {
            reference: seen.id,
            kind: seen.kind,
            model: seen.model,
            position: seen.position,
            rotation: seen.rotation,
            velocity: seen.velocity,
            engine: seen.engine,
            body: seen.body,
            flags: seen.flags,
            seat: seen.seat,
            appearance: Appearance {
                outfit,
                dirt,
                plate: None,
            },
        }
    }
}

/// The report of entity `id` as the recording has it, when the server still gives it a generation.
fn report(seen: &Seen, id: EntityId, view: &Update) -> Option<Report> {
    let shared = view.entities.iter().find(|shared| shared.id == id)?;
    let body = Body {
        position: seen.position,
        rotation: seen.rotation,
        velocity: seen.velocity,
        engine: seen.engine,
        body: seen.body,
        flags: seen.flags,
        ..shared.body
    };
    Some(Report {
        id,
        generation: shared.generation,
        body: PackedBody::pack(&body).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::order::StreetAnswer;

    fn one(id: u32, kind: Kind, x: f32, seat: Option<(u32, i8)>) -> Seen {
        Seen {
            id,
            kind: kind.code(),
            model: 7,
            position: [x, 0.0, 0.0],
            rotation: [0.0; 3],
            velocity: [0.0; 3],
            engine: 100.0,
            body: 0.0,
            flags: 0,
            seat,
        }
    }

    fn recorded(views: &[(u64, Vec<Seen>)]) -> Streets {
        let text: Vec<String> = views
            .iter()
            .map(|(t, e)| {
                json(&Line {
                    t: Some(*t),
                    e: e.clone(),
                    looks: Vec::new(),
                })
            })
            .collect();
        Streets::parse(&text.join("\n")).unwrap()
    }

    #[test]
    fn a_car_is_proposed_with_who_sits_in_it_and_again_only_when_it_was_not_answered() {
        let all = vec![
            one(1, Kind::Vehicle, 0.0, None),
            one(2, Kind::Ped, 0.0, Some((1, -1))),
            one(3, Kind::Ped, 5.0, None),
        ];
        let mut streets = recorded(&[(400, all)]);
        let proposed = |sent: &[ToServer]| match sent {
            [ToServer::Street { entities }] => entities.iter().map(|e| e.reference).collect(),
            _ => Vec::new(),
        };
        let start = Duration::from_secs(9);
        let (sent, reports) = streets.step(start, None);
        assert_eq!(proposed(&sent), [1, 2, 3]);
        assert!(reports.is_empty(), "the server gave none of them an id yet");
        assert!(streets.step(start, None).0.is_empty());
        streets.heard(&Order::StreetAnswer(StreetAnswer {
            accepted: vec![(1, 1 << 20), (2, (1 << 20) + 1)],
            refused: vec![(3, 4)],
        }));
        assert_eq!(streets.count(), (2, 1));
        let (sent, _) = streets.step(start + PROPOSE_AGAIN, None);
        assert_eq!(proposed(&sent), [3]);
    }

    #[test]
    fn a_file_that_is_no_recording_is_refused_with_its_line() {
        assert!(Streets::parse("").is_err());
        let error = Streets::parse("{\"t\":1}\nseconds,x,y").unwrap_err();
        assert!(error.starts_with("line 2"), "{error}");
    }
}
