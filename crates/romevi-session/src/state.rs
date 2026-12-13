//! Players' state on the wire (protocol 14): packed binary, sent as deltas.
//!
//! Every 50 ms a game sends its player's state ([`Sync`]) and the server answers with the state
//! of the players near it ([`View`]). Both travel as one UDP datagram on the `MOTION` lane, or
//! as `SYNC <length>` / `VIEW <length>` and their bytes on TCP when the server has no UDP
//! endpoint.
//!
//! **Packed.** A sample is quantized once ([`Packed`]): positions are the f32 bits, a heading
//! 1/65536 of a turn, velocities centimetres a second, vehicle rotations hundredths of a degree.
//! What two ends compare and keep is the packed form, so a delta's baseline is the same bytes on
//! both.
//!
//! **Deltas.** A player's entry starts with a mask of the parts it carries ([`part`]); a part
//! that did not change since the baseline is left out, so a player at rest costs two bytes. A
//! game names the last view it decoded (`ack`) and the server encodes against what it sent in
//! that view (`base`); the server names the last sample of the game's it decoded and the game
//! encodes its own against that. An end that no longer has the baseline asked for sends in
//! full (`base` 0). A view lists every player in range: one it no longer lists is out of range.

use std::collections::{BTreeMap, VecDeque};

use crate::{Action, Combat, Error, Gait, PlayerId, Ride, Transform, action};

/// The parts of a player's entry, as bits of its mask.
pub mod part {
    pub const POSITION: u8 = 1 << 0;
    pub const HEADING: u8 = 1 << 1;
    pub const VELOCITY: u8 = 1 << 2;
    /// Gait and action flags.
    pub const MOVE: u8 = 1 << 3;
    pub const MODEL: u8 = 1 << 4;
    pub const RIDE: u8 = 1 << 5;
    pub const COMBAT: u8 = 1 << 6;
    /// The player has no pose (loading, or gone from the world); nothing follows.
    pub const ABSENT: u8 = 1 << 7;
    pub const ALL: u8 = (1 << 7) - 1;
}

/// How many views or samples an end keeps as baselines: 1.6 s at 20 a second.
pub const BASELINES: usize = 32;

/// The largest entry: a full sample with a ride and an aim point.
pub const MAX_ENTRY: usize = 10 + 1 + 12 + 2 + 6 + 3 + 8 + 34 + 21;

/// A vehicle as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedRide {
    pub model: u64,
    pub seat: i8,
    pub position: [u32; 3],
    pub rotation: [i16; 3],
    pub velocity: [i16; 3],
}

/// A fighting state as it travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedCombat {
    pub weapon: u32,
    pub health: u16,
    pub max_health: u16,
    pub aim: Option<[u32; 3]>,
}

/// A sample as it travels: what both ends compare and keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packed {
    pub position: [u32; 3],
    pub heading: u16,
    pub velocity: [i16; 3],
    pub gait: u8,
    pub flags: u16,
    pub model: u64,
    pub ride: Option<PackedRide>,
    pub combat: Option<PackedCombat>,
}

fn bits(values: [f32; 3]) -> [u32; 3] {
    values.map(f32::to_bits)
}

fn floats(values: [u32; 3]) -> [f32; 3] {
    values.map(f32::from_bits)
}

/// Centimetres a second, saturating at ±327 m/s.
fn centi(value: f32) -> i16 {
    (value * 100.0).round().clamp(-32767.0, 32767.0) as i16
}

fn uncenti(value: i16) -> f32 {
    f32::from(value) / 100.0
}

fn turn(heading: f32) -> u16 {
    let turns = heading.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
    ((turns * 65536.0).round() as u32 & 0xFFFF) as u16
}

fn unturn(value: u16) -> f32 {
    let angle = f32::from(value) / 65536.0 * std::f32::consts::TAU;
    // Back in (-π, π], as headings are read from the game.
    if angle > std::f32::consts::PI {
        angle - std::f32::consts::TAU
    } else {
        angle
    }
}

/// Hundredths of a degree, wrapped into ±180°.
fn centidegrees(value: f32) -> i16 {
    let wrapped = (value + 180.0).rem_euclid(360.0) - 180.0;
    (wrapped * 100.0).round().clamp(-18000.0, 18000.0) as i16
}

impl Packed {
    /// Quantize a sample.
    pub fn pack(pose: Transform) -> Self {
        let action = pose.action();
        Self {
            position: bits(pose.position()),
            heading: turn(pose.heading()),
            velocity: action.velocity.map(centi),
            gait: action.gait as u8,
            flags: action.flags & action::KNOWN,
            model: pose.model(),
            ride: pose.ride().map(|ride| PackedRide {
                model: ride.model,
                seat: ride.seat,
                position: bits(ride.position),
                rotation: ride.rotation.map(centidegrees),
                velocity: ride.velocity.map(centi),
            }),
            combat: pose.combat().map(|combat| PackedCombat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(bits),
            }),
        }
    }

    /// The sample this stands for; one with a non-finite number or a bad seat is refused.
    pub fn unpack(&self) -> Result<Transform, Error> {
        Transform::new(floats(self.position), unturn(self.heading))?
            .with_action(Action {
                velocity: self.velocity.map(uncenti),
                gait: Gait::from_u8(self.gait).ok_or(Error::BadFrame)?,
                flags: self.flags & action::KNOWN,
            })?
            .with_model(self.model)
            .with_ride(self.ride.map(|ride| Ride {
                model: ride.model,
                seat: ride.seat,
                position: floats(ride.position),
                rotation: ride.rotation.map(|v| f32::from(v) / 100.0),
                velocity: ride.velocity.map(uncenti),
            }))?
            .with_combat(self.combat.map(|combat| Combat {
                weapon: combat.weapon,
                health: combat.health,
                max_health: combat.max_health,
                aim: combat.aim.map(floats),
            }))
    }

    /// The parts that differ from `base`; all of them without one.
    pub fn changed(&self, base: Option<&Self>) -> u8 {
        let Some(base) = base else {
            return part::ALL;
        };
        let mut mask = 0;
        for (bit, differs) in [
            (part::POSITION, self.position != base.position),
            (part::HEADING, self.heading != base.heading),
            (part::VELOCITY, self.velocity != base.velocity),
            (
                part::MOVE,
                self.gait != base.gait || self.flags != base.flags,
            ),
            (part::MODEL, self.model != base.model),
            (part::RIDE, self.ride != base.ride),
            (part::COMBAT, self.combat != base.combat),
        ] {
            if differs {
                mask |= bit;
            }
        }
        mask
    }
}

/// Bytes being written.
#[derive(Default)]
pub(crate) struct Writer(pub Vec<u8>);

impl Writer {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    /// LEB128.
    fn varint(&mut self, mut v: u64) {
        loop {
            let byte = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                self.0.push(byte);
                return;
            }
            self.0.push(byte | 0x80);
        }
    }
    fn three_u32(&mut self, v: [u32; 3]) {
        v.into_iter().for_each(|v| self.u32(v));
    }
    fn three_i16(&mut self, v: [i16; 3]) {
        v.into_iter().for_each(|v| self.i16(v));
    }
}

/// Bytes being read; running out is a bad frame.
pub(crate) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let (head, rest) = self.0.split_at_checked(N).ok_or(Error::BadFrame)?;
        self.0 = rest;
        head.try_into().map_err(|_| Error::BadFrame)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        self.take().map(u16::from_le_bytes)
    }
    fn i16(&mut self) -> Result<i16, Error> {
        self.take().map(i16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32, Error> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, Error> {
        self.take().map(u64::from_le_bytes)
    }
    fn varint(&mut self) -> Result<u64, Error> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7F) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::BadFrame)
    }
    fn three_u32(&mut self) -> Result<[u32; 3], Error> {
        Ok([self.u32()?, self.u32()?, self.u32()?])
    }
    fn three_i16(&mut self) -> Result<[i16; 3], Error> {
        Ok([self.i16()?, self.i16()?, self.i16()?])
    }
    fn end(&self) -> Result<(), Error> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::BadFrame)
        }
    }
}

/// Write `sample` as the parts that differ from `base` (all of them without one).
fn write_sample(out: &mut Writer, sample: Option<&Packed>, base: Option<&Packed>) {
    let Some(sample) = sample else {
        out.u8(part::ABSENT);
        return;
    };
    let mask = sample.changed(base);
    out.u8(mask);
    if mask & part::POSITION != 0 {
        out.three_u32(sample.position);
    }
    if mask & part::HEADING != 0 {
        out.u16(sample.heading);
    }
    if mask & part::VELOCITY != 0 {
        out.three_i16(sample.velocity);
    }
    if mask & part::MOVE != 0 {
        out.u8(sample.gait);
        out.u16(sample.flags);
    }
    if mask & part::MODEL != 0 {
        out.u64(sample.model);
    }
    if mask & part::RIDE != 0 {
        match &sample.ride {
            None => out.u8(0),
            Some(ride) => {
                out.u8(1);
                out.u64(ride.model);
                out.u8(ride.seat as u8);
                out.three_u32(ride.position);
                out.three_i16(ride.rotation);
                out.three_i16(ride.velocity);
            }
        }
    }
    if mask & part::COMBAT != 0 {
        match &sample.combat {
            None => out.u8(0),
            Some(combat) => {
                out.u8(if combat.aim.is_some() { 2 } else { 1 });
                out.u32(combat.weapon);
                out.u16(combat.health);
                out.u16(combat.max_health);
                if let Some(aim) = combat.aim {
                    out.three_u32(aim);
                }
            }
        }
    }
}

/// Read a sample written against `base`. A delta (a mask without every part) needs a base.
fn read_sample(input: &mut Reader<'_>, base: Option<&Packed>) -> Result<Option<Packed>, Error> {
    let mask = input.u8()?;
    if mask == part::ABSENT {
        return Ok(None);
    }
    if mask & part::ABSENT != 0 {
        return Err(Error::BadFrame);
    }
    let mut sample = match base {
        Some(base) => *base,
        None if mask == part::ALL => Packed {
            position: [0; 3],
            heading: 0,
            velocity: [0; 3],
            gait: 0,
            flags: 0,
            model: 0,
            ride: None,
            combat: None,
        },
        None => return Err(Error::BadFrame),
    };
    if mask & part::POSITION != 0 {
        sample.position = input.three_u32()?;
    }
    if mask & part::HEADING != 0 {
        sample.heading = input.u16()?;
    }
    if mask & part::VELOCITY != 0 {
        sample.velocity = input.three_i16()?;
    }
    if mask & part::MOVE != 0 {
        sample.gait = input.u8()?;
        sample.flags = input.u16()?;
    }
    if mask & part::MODEL != 0 {
        sample.model = input.u64()?;
    }
    if mask & part::RIDE != 0 {
        sample.ride = match input.u8()? {
            0 => None,
            1 => Some(PackedRide {
                model: input.u64()?,
                seat: input.u8()? as i8,
                position: input.three_u32()?,
                rotation: input.three_i16()?,
                velocity: input.three_i16()?,
            }),
            _ => return Err(Error::BadFrame),
        };
    }
    if mask & part::COMBAT != 0 {
        sample.combat = match input.u8()? {
            0 => None,
            kind @ (1 | 2) => Some(PackedCombat {
                weapon: input.u32()?,
                health: input.u16()?,
                max_health: input.u16()?,
                aim: if kind == 2 {
                    Some(input.three_u32()?)
                } else {
                    None
                },
            }),
            _ => return Err(Error::BadFrame),
        };
    }
    // Every sample must stand for a real pose.
    sample.unpack()?;
    Ok(Some(sample))
}

const SYNC_TAG: u8 = b'S';
const VIEW_TAG: u8 = b'V';

/// What a game sends every 50 ms: its own player's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sync {
    /// The world the game is in.
    pub epoch: u64,
    /// This sample's number (wrapping, never 0).
    pub sequence: u32,
    /// The last view the game decoded; 0 for none.
    pub ack: u32,
    /// The sample of its own this one is a delta against; 0 when sent in full.
    pub base: u32,
    pub sample: Option<Packed>,
}

impl Sync {
    pub fn encode(&self, base: Option<&Packed>) -> Vec<u8> {
        let mut out = Writer::default();
        out.u8(SYNC_TAG);
        out.u64(self.epoch);
        out.u32(self.sequence);
        out.u32(self.ack);
        out.u32(if base.is_some() { self.base } else { 0 });
        write_sample(&mut out, self.sample.as_ref(), base);
        out.0
    }

    /// Read a sync; `baseline` finds the game's earlier sample by number.
    pub fn decode(bytes: &[u8], baseline: impl Fn(u32) -> Option<Packed>) -> Result<Self, Error> {
        let mut input = Reader::new(bytes);
        if input.u8()? != SYNC_TAG {
            return Err(Error::BadFrame);
        }
        let epoch = input.u64()?;
        let sequence = input.u32()?;
        let ack = input.u32()?;
        let base = input.u32()?;
        let base_sample = match base {
            0 => None,
            number => Some(baseline(number).ok_or(Error::BadFrame)?),
        };
        let sample = read_sample(&mut input, base_sample.as_ref())?;
        input.end()?;
        if sequence == 0 {
            return Err(Error::BadFrame);
        }
        Ok(Self {
            epoch,
            sequence,
            ack,
            base,
            sample,
        })
    }
}

/// What the server sends a game in answer: the players near it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// This view's number for this game (wrapping, never 0).
    pub number: u32,
    /// The server's clock, in milliseconds since it started (wrapping): when these were current.
    pub time: u32,
    /// The view this one is a delta against; 0 when sent in full.
    pub base: u32,
    /// The last sample of the game's the server decoded; 0 for none.
    pub ack: u32,
    /// The roster's revision: when it differs from the one the game holds, it asks again.
    pub revision: u64,
    pub epoch: u64,
    /// Every player in range, nearest first, with their state.
    pub players: Vec<(PlayerId, Option<Packed>)>,
}

/// The most players one view lists.
pub const MAX_VIEW: usize = 64;

impl View {
    /// The players as a map, to keep as a baseline.
    pub fn baseline(&self) -> BTreeMap<PlayerId, Option<Packed>> {
        self.players.iter().copied().collect()
    }

    pub fn encode(&self, base: Option<&BTreeMap<PlayerId, Option<Packed>>>) -> Vec<u8> {
        let mut out = Writer::default();
        out.u8(VIEW_TAG);
        out.u32(self.number);
        out.u32(self.time);
        out.u32(if base.is_some() { self.base } else { 0 });
        out.u32(self.ack);
        out.u64(self.revision);
        out.u64(self.epoch);
        out.u8(self.players.len().min(MAX_VIEW) as u8);
        for (id, sample) in self.players.iter().take(MAX_VIEW) {
            out.varint(id.get());
            let before = base.and_then(|base| base.get(id)).and_then(Option::as_ref);
            write_sample(&mut out, sample.as_ref(), before);
        }
        out.0
    }

    /// Read a view; `baseline` finds an earlier view's players by number.
    pub fn decode(
        bytes: &[u8],
        baseline: impl Fn(u32) -> Option<BTreeMap<PlayerId, Option<Packed>>>,
    ) -> Result<Self, Error> {
        let mut input = Reader::new(bytes);
        if input.u8()? != VIEW_TAG {
            return Err(Error::BadFrame);
        }
        let number = input.u32()?;
        let time = input.u32()?;
        let base = input.u32()?;
        let ack = input.u32()?;
        let revision = input.u64()?;
        let epoch = input.u64()?;
        let count = usize::from(input.u8()?);
        if number == 0 || count > MAX_VIEW {
            return Err(Error::BadFrame);
        }
        let before = match base {
            0 => None,
            number => Some(baseline(number).ok_or(Error::BadFrame)?),
        };
        let mut players: Vec<(PlayerId, Option<Packed>)> = Vec::with_capacity(count);
        for _ in 0..count {
            let id = PlayerId::new(input.varint()?);
            if id.get() == 0 || players.iter().any(|(seen, _)| *seen == id) {
                return Err(Error::BadFrame);
            }
            let base = before
                .as_ref()
                .and_then(|before| before.get(&id))
                .and_then(Option::as_ref);
            players.push((id, read_sample(&mut input, base)?));
        }
        input.end()?;
        Ok(Self {
            number,
            time,
            base,
            ack,
            revision,
            epoch,
            players,
        })
    }
}

/// The last [`BASELINES`] things an end sent or decoded, by number.
#[derive(Clone, Debug)]
pub struct Baselines<T> {
    kept: VecDeque<(u32, T)>,
}

impl<T> Default for Baselines<T> {
    fn default() -> Self {
        Self {
            kept: VecDeque::new(),
        }
    }
}

impl<T: Clone> Baselines<T> {
    pub fn keep(&mut self, number: u32, value: T) {
        if self.kept.len() == BASELINES {
            self.kept.pop_front();
        }
        self.kept.retain(|(kept, _)| *kept != number);
        self.kept.push_back((number, value));
    }

    pub fn get(&self, number: u32) -> Option<T> {
        self.kept
            .iter()
            .rev()
            .find(|(kept, _)| *kept == number)
            .map(|(_, value)| value.clone())
    }

    pub fn latest(&self) -> Option<&(u32, T)> {
        self.kept.back()
    }

    pub fn clear(&mut self) {
        self.kept.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DRIVER, action};

    fn full() -> Transform {
        Transform::new([1.0, -2.5, 30.25], 1.0)
            .unwrap()
            .with_action(Action {
                velocity: [4.2, -1.0, 0.5],
                gait: Gait::Sprint,
                flags: action::JUMPING | action::AIMING,
            })
            .unwrap()
            .with_model(0x6B13_B6B4_3F95_9856)
            .with_ride(Some(Ride {
                model: 0xdead_beef_1234,
                seat: DRIVER,
                position: [1.0, 2.0, 3.5],
                rotation: [0.5, -2.25, 179.0],
                velocity: [20.0, 0.0, -1.0],
            }))
            .unwrap()
            .with_combat(Some(Combat {
                weapon: 0x7F02_43FE,
                health: 175,
                max_health: 200,
                aim: Some([10.0, 20.0, 1.5]),
            }))
            .unwrap()
    }

    #[test]
    fn a_sample_survives_packing_within_its_quantum() {
        let pose = full();
        let back = Packed::pack(pose).unpack().unwrap();
        assert_eq!(back.position(), pose.position());
        assert!((back.heading() - pose.heading()).abs() < 1e-3);
        assert_eq!(back.action().gait, Gait::Sprint);
        assert_eq!(back.action().flags, pose.action().flags);
        assert!((back.action().velocity[0] - 4.2).abs() < 0.01);
        assert_eq!(back.ride().unwrap().rotation, [0.5, -2.25, 179.0]);
        assert_eq!(back.combat(), pose.combat());
        assert_eq!(back.model(), pose.model());
        // Packing what was unpacked changes nothing: both ends keep the same baseline.
        assert_eq!(Packed::pack(back), Packed::pack(pose));
        // Headings come back in (-π, π].
        let west = Transform::new([0.0; 3], -3.0).unwrap();
        assert!((Packed::pack(west).unpack().unwrap().heading() + 3.0).abs() < 1e-3);
    }

    #[test]
    fn a_player_at_rest_costs_two_bytes_and_a_change_only_its_part() {
        let id = PlayerId::new(3);
        let still = Packed::pack(full());
        let mut moved = still;
        moved.position[0] = 2.0f32.to_bits();
        let first = View {
            number: 1,
            time: 100,
            base: 0,
            ack: 0,
            revision: 4,
            epoch: 0,
            players: vec![(id, Some(still))],
        };
        let full_bytes = first.encode(None);
        let keep = first.baseline();
        let second = View {
            number: 2,
            time: 150,
            base: 1,
            players: vec![(id, Some(still))],
            ..first.clone()
        };
        let resting = second.encode(Some(&keep));
        // The header, then the player's id and an empty mask.
        assert_eq!(resting.len(), 34 + 2);
        assert_eq!(full_bytes.len(), 34 + MAX_ENTRY - 9);
        let third = View {
            number: 3,
            players: vec![(id, Some(moved))],
            ..second.clone()
        };
        let moving = third.encode(Some(&keep));
        assert_eq!(moving.len(), resting.len() + 12);
        let lookup = |number: u32| (number == 1).then(|| keep.clone());
        assert_eq!(View::decode(&full_bytes, lookup).unwrap(), first);
        assert_eq!(View::decode(&resting, lookup).unwrap(), second);
        assert_eq!(View::decode(&moving, lookup).unwrap(), third);
        // Without the baseline a delta cannot be read.
        assert!(View::decode(&moving, |_| None).is_err());
    }

    #[test]
    fn a_sync_carries_the_game_s_sample_and_its_acknowledgements() {
        let sample = Packed::pack(full());
        let sync = Sync {
            epoch: 2,
            sequence: 9,
            ack: 40,
            base: 8,
            sample: Some(sample),
        };
        let bytes = sync.encode(Some(&sample));
        assert_eq!(bytes.len(), 1 + 8 + 4 + 4 + 4 + 1);
        assert_eq!(
            Sync::decode(&bytes, |n| (n == 8).then_some(sample)).unwrap(),
            sync
        );
        let gone = Sync {
            sample: None,
            base: 0,
            ..sync.clone()
        };
        assert_eq!(Sync::decode(&gone.encode(None), |_| None).unwrap(), gone);
    }

    #[test]
    fn malformed_bytes_are_refused() {
        let sample = Packed::pack(full());
        let bytes = Sync {
            epoch: 1,
            sequence: 1,
            ack: 0,
            base: 0,
            sample: Some(sample),
        }
        .encode(None);
        for cut in 0..bytes.len() {
            assert!(Sync::decode(&bytes[..cut], |_| None).is_err(), "{cut}");
        }
        let mut long = bytes.clone();
        long.push(0);
        assert!(Sync::decode(&long, |_| None).is_err());
        // A non-finite position or an unknown gait is not a pose.
        let mut nan = sample;
        nan.position[0] = f32::NAN.to_bits();
        let mut out = Writer::default();
        write_sample(&mut out, Some(&nan), None);
        assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
        let mut gait = sample;
        gait.gait = 9;
        let mut out = Writer::default();
        write_sample(&mut out, Some(&gait), None);
        assert!(read_sample(&mut Reader::new(&out.0), None).is_err());
        // A view may not list a player twice.
        let id = PlayerId::new(5);
        let twice = View {
            number: 1,
            time: 0,
            base: 0,
            ack: 0,
            revision: 0,
            epoch: 0,
            players: vec![(id, None), (id, None)],
        }
        .encode(None);
        assert!(View::decode(&twice, |_| None).is_err());
    }

    #[test]
    fn baselines_keep_the_last_ones() {
        let mut kept = Baselines::default();
        for n in 1..=40u32 {
            kept.keep(n, n * 2);
        }
        assert_eq!(kept.get(40), Some(80));
        assert_eq!(kept.get(9), Some(18));
        assert_eq!(kept.get(8), None);
        assert_eq!(kept.latest(), Some(&(40, 80)));
    }
}
