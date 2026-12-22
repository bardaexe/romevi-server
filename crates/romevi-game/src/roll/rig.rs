// Copyright (c) 2026 traidy2222 and the FasterMP (formerly SixM) contributors.
// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Ported from FasterMP, https://github.com/traidy2222/FasterMP, commit 7f158665:
// `mods/sixm/src/tumble.rs` (`Rig`, `Rig::new`, `stands_on`, `holding`, `frame_toward`, `Frame`,
// `pitch`, `FLAT`, `UPRIGHT`, `SOLE`). Changed by the ROME VI contributors, 2026: the frame is
// built in steps (the torso, each leg, each arm, the whole body); named constants.

//! The body as the roll moves it: its parts at the start, and each moment's joints and the turn
//! of the whole body.

use super::keys::{SECONDS, Shape, wrap};
use super::limbs::{Arm, Joint, Leg, Pivot};
use super::vector::{Axes, Q, V, add, arc, axis, dot, len, rotate, scale, smooth, sub, valid};
use crate::pose::math::{conj, mul};

/// How thick a sole is under the ankle (metres): where the floor is under a standing body.
const SOLE: f32 = 0.10;
/// Where the toes point from the ankle on a level foot (right, ahead, up), metres.
const FLAT: V = [0.0, 0.14, -0.06];
/// How far a body standing straight leans forward anyway (radians).
const UPRIGHT: f32 = 0.05;
/// The most a body that leans at the start is taken to lean (radians).
const MOST_TILT: f32 = 0.9;
/// A floor the game gives is believed only this far (metres) below and above the soles.
const FLOOR_BELOW: f32 = -0.45;
const FLOOR_ABOVE: f32 = 0.30;
/// How far a thigh swings out to its side at its highest (radians), and the thigh's angle at
/// which it does.
const SPLAY: f32 = 0.16;
const SPLAY_AT: f32 = 1.8;
/// How far a foot is kept level against the shin (radians): down, up.
const FOOT_DOWN: f32 = -0.65;
const FOOT_UP: f32 = 0.55;
/// A foot is kept level less once it is this far off (radians), over this much more.
const FOOT_LOOSE: f32 = 0.9;
const FOOT_LOOSE_OVER: f32 = 0.8;
/// Where the toes and the heel are from the ankle on a foot (right, ahead, up), metres.
const TOE: V = [0.0, 0.15, -0.07];
const HEEL: V = [0.0, -0.03, -0.07];
/// The body's points that must stay above the floor, by how thick each is (metres).
const HEAD_THICK: f32 = 0.15;
const SPINE_THICK: f32 = 0.13;
const BACK_THICK: f32 = 0.14;
const HIP_THICK: f32 = 0.12;
const KNEE_THICK: f32 = 0.07;
const ANKLE_THICK: f32 = SOLE - 0.02;
const FOOT_THICK: f32 = 0.03;
const SHOULDER_THICK: f32 = 0.10;
/// The way an elbow bends while the hands are placed (right, ahead, up).
const ELBOW_POLE: V = [0.75, -0.35, -0.6];
/// The arm's reach the hands' keys are a share of (metres).
const KEYED_REACH: f32 = 0.55;
/// The body faces its way between these moments of the roll (0 to 1), easing in and out.
const FACE_FROM: f32 = 0.16;
const FACE_TO: f32 = 0.74;
const FACE_OUT: f32 = 0.22;
/// The whole body is never moved farther than this from where it was (metres).
const MOST_MOVED: f32 = 2.0;

/// The body's parts at the start of a roll, in its space.
pub struct Rig {
    pub axes: Axes,
    pub head: V,
    pub spine: Pivot,
    pub spine_at: V,
    pub chin: Option<Pivot>,
    /// Each leg with its hip's place.
    pub legs: [(Leg, V); 2],
    /// Each foot's toes from its ankle.
    pub toes: [Option<V>; 2],
    /// The bones held as they were.
    pub held: Vec<Joint>,
    /// Each arm with its shoulder's place.
    pub arms: [Option<(Arm, V)>; 2],
    /// The floor's height along `axes.up`.
    pub ground: f32,
    /// How far the body leans forward at the start.
    pub tilt: f32,
}

/// One moment of a roll: the joints, and how the whole body is turned and moved.
#[derive(Clone, Debug)]
pub struct Frame {
    /// How far the body has turned over, radians.
    pub angle: f32,
    pub joints: Vec<Joint>,
    /// The whole body's turn about `from`, which then goes to `to`.
    pub turn: Q,
    pub from: V,
    pub to: V,
}

impl Frame {
    /// Where place `p` goes.
    pub fn moved(&self, p: V) -> V {
        add(self.to, rotate(self.turn, sub(p, self.from)))
    }
}

/// A direction from the hip or knee `angle` radians forward from hanging down.
fn pitch(angle: f32) -> V {
    [0.0, angle.sin(), -angle.cos()]
}

/// What one frame is built of: the joints, and the body's points with their thickness.
struct Building {
    joints: Vec<Joint>,
    points: Vec<(V, f32)>,
}

impl Rig {
    /// The parts of a body at the start, its soles on the floor.
    pub fn new(
        axes: Axes,
        head: V,
        (spine, spine_at): (Pivot, V),
        legs: [(Leg, V); 2],
        arms: [Option<(Arm, V)>; 2],
    ) -> Option<Rig> {
        let ground = legs
            .iter()
            .map(|(leg, hip)| dot(add(*hip, add(leg.upper, leg.lower)), axes.up) - SOLE)
            .fold(f32::INFINITY, f32::min);
        let torso = sub(head, spine_at);
        let tilt =
            (dot(torso, axes.forward).atan2(dot(torso, axes.up)) - UPRIGHT).clamp(0.0, MOST_TILT);
        let rig = Rig {
            axes,
            head,
            spine,
            spine_at,
            chin: None,
            legs,
            toes: [None; 2],
            held: Vec::new(),
            arms,
            ground,
            tilt,
        };
        (ground.is_finite() && tilt.is_finite()).then_some(rig)
    }

    /// The floor the game gives, where it can be the floor under the soles.
    pub fn stands_on(mut self, floor: Option<f32>) -> Rig {
        if let Some(floor) =
            floor.filter(|floor| (FLOOR_BELOW..FLOOR_ABOVE).contains(&(floor - self.ground)))
        {
            self.ground = floor;
        }
        self
    }

    /// The bones the roll turns itself, the chin's and the hands' among them.
    pub fn driven(&self) -> Vec<usize> {
        let mut driven = vec![self.spine.index];
        driven.extend(self.chin.map(|chin| chin.index));
        for (leg, _) in &self.legs {
            driven.extend([leg.hip.index, leg.knee.index]);
            driven.extend(leg.ankle.map(|ankle| ankle.index));
        }
        for (arm, _) in self.arms.iter().flatten() {
            driven.extend([arm.shoulder.index, arm.elbow.index]);
        }
        driven
    }

    /// The torso's joints and points: the back bent at the spine, the chin down.
    fn torso(&self, shape: &Shape, lean: Q, building: &mut Building) {
        let bent = |v: V| add(self.spine_at, rotate(lean, sub(v, self.spine_at)));
        building.joints.extend(self.held.iter().copied());
        building.joints.push(self.spine.turned(lean));
        if let Some(chin) = self.chin {
            building
                .joints
                .push(chin.turned(axis(self.axes.right, -shape.chin)));
        }
        building.points.push((bent(self.head), HEAD_THICK));
        building.points.push((self.spine_at, SPINE_THICK));
        building
            .points
            .push((bent(scale(add(self.head, self.spine_at), 0.5)), BACK_THICK));
    }

    /// Leg `i`'s joints and points (0: the left), the body turned over `spin` radians.
    fn leg(&self, i: usize, shape: &Shape, spin: f32, building: &mut Building) -> Option<()> {
        let (leg, hip) = &self.legs[i];
        let axes = &self.axes;
        let side = if i == 0 { -1.0 } else { 1.0 };
        let (thigh, shin) = (shape.thigh[i], shape.thigh[i] - shape.knee[i]);
        let splay = axis(
            [0.0, 0.0, 1.0],
            -side * SPLAY * (thigh / SPLAY_AT).clamp(0.0, 1.0),
        );
        let aimed = |angle: f32| axes.map(rotate(splay, pitch(angle)));
        let (up, down) = (
            scale(aimed(thigh), len(leg.upper)),
            scale(aimed(shin), len(leg.lower)),
        );
        let high = arc(leg.upper, up)?;
        let low = arc(leg.lower, down)?;
        building.joints.push(leg.hip.turned(high));
        building.joints.push(leg.knee.turned(mul(conj(high), low)));
        let level = -wrap(shin + spin);
        let flat = level.clamp(FOOT_DOWN, FOOT_UP)
            * (1.0 - smooth((level.abs() - FOOT_LOOSE) / FOOT_LOOSE_OVER));
        let foot_turn = axis([1.0, 0.0, 0.0], shin + flat);
        if let Some(foot) = leg.ankle {
            let toes = match self.toes[i] {
                Some(toes) => arc(toes, axes.map(rotate(splay, rotate(foot_turn, FLAT))))?,
                None => axis(axes.right, shin + flat),
            };
            building.joints.push(foot.turned(mul(conj(low), toes)));
        }
        let (knee, ankle) = (add(*hip, up), add(add(*hip, up), down));
        let toe = add(ankle, axes.map(rotate(foot_turn, TOE)));
        let heel = add(ankle, axes.map(rotate(foot_turn, HEEL)));
        building.points.extend([
            (*hip, HIP_THICK),
            (knee, KNEE_THICK),
            (ankle, ANKLE_THICK),
            (toe, FOOT_THICK),
            (heel, FOOT_THICK),
        ]);
        Some(())
    }

    /// Arm `i`'s joints and its shoulder's point (0: the left), the back bent `lean`.
    fn arm(&self, i: usize, shape: &Shape, lean: Q, building: &mut Building) {
        let Some((arm, shoulder)) = &self.arms[i] else {
            return;
        };
        let side = if i == 0 { -1.0 } else { 1.0 };
        building.points.push((
            add(self.spine_at, rotate(lean, sub(*shoulder, self.spine_at))),
            SHOULDER_THICK,
        ));
        let torso = axis([1.0, 0.0, 0.0], -shape.bend);
        let [x, y, z] = shape.hand[i];
        let reach = len(arm.upper) + len(arm.lower);
        let hand = scale(rotate(torso, [side * x, y, z]), reach / KEYED_REACH);
        let pole = rotate(torso, [side * ELBOW_POLE[0], ELBOW_POLE[1], ELBOW_POLE[2]]);
        if let Some(pair) = arm.aim(&self.axes, hand, pole, lean) {
            building.joints.extend(pair);
        }
    }

    /// The moment `t` seconds into a roll along `travel` (radians from where the body faces),
    /// the body facing `goal` at its middle; backward or forward, leading right or left.
    pub fn frame(
        &self,
        t: f32,
        (travel, goal): (f32, f32),
        back: bool,
        right: bool,
    ) -> Option<Frame> {
        let shape = Shape::at(t, back, right);
        let lean = axis(self.axes.right, self.tilt - shape.bend);
        let spin = if back { shape.angle } else { -shape.angle };
        let mut building = Building {
            joints: Vec::new(),
            points: Vec::new(),
        };
        self.torso(&shape, lean, &mut building);
        for i in 0..2 {
            self.leg(i, &shape, spin, &mut building)?;
        }
        for i in 0..2 {
            self.arm(i, &shape, lean, &mut building);
        }
        self.whole(t / SECONDS, &shape, (travel, goal), building)
    }

    /// The whole body's turn over and about, its centre kept on the floor.
    fn whole(
        &self,
        u: f32,
        shape: &Shape,
        (travel, goal): (f32, f32),
        building: Building,
    ) -> Option<Frame> {
        let axes = &self.axes;
        let facing =
            goal * smooth(u / FACE_FROM) * (1.0 - smooth((u - FACE_TO) / FACE_OUT)) + shape.twist;
        let across = rotate(axis(axes.up, travel), axes.right);
        let turn = mul(axis(across, -shape.angle), axis(axes.up, facing));
        let points = &building.points;
        // The middle of the head, the spine, the back and both hips.
        let centre_points = points
            .iter()
            .take(3)
            .chain(points.iter().skip(3).step_by(5).take(2));
        let centre = scale(
            centre_points.fold([0.0; 3], |sum, p| add(sum, p.0)),
            1.0 / 5.0,
        );
        let below = points
            .iter()
            .map(|(p, thick)| thick - dot(rotate(turn, sub(*p, centre)), axes.up))
            .fold(f32::NEG_INFINITY, f32::max);
        let middle = scale(add(self.legs[0].1, self.legs[1].1), 0.5);
        let level = sub(middle, scale(axes.up, dot(middle, axes.up)));
        let to = add(level, scale(axes.up, self.ground + below));
        let frame = Frame {
            angle: shape.angle,
            joints: building.joints,
            turn,
            from: centre,
            to,
        };
        (valid(turn) && len(sub(to, centre)) < MOST_MOVED).then_some(frame)
    }
}
