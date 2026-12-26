// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the watchers received, held against what was true: the poses themselves, and what a
//! game's own playback ([`Remotes`]) draws of them at 60 frames a second.

use std::collections::BTreeMap;

use romevi_link::headless::route::distance;
use romevi_session::remote::Remotes;

use super::record::{Kind, Record, Sent, Subject, Watcher};

/// The first moments of a watcher's views are its playback finding its delay, in milliseconds.
const SETTLES: f64 = 2500.0;
/// Milliseconds a second.
const MILLIS: f64 = 1000.0;
/// A game's frame, in milliseconds.
const FRAME: f64 = MILLIS / 60.0;
/// The oldest pose a view is taken to show, in milliseconds.
const OLDEST: f64 = 3000.0;
/// Two poses nearer than this, in metres, are one place: which was sent when is not told.
const SAME_PLACE: f32 = 0.01;
/// The longest a drawn thing is looked for behind the true one, and how finely, milliseconds.
const LONGEST_BEHIND: usize = 600;
const BEHIND_STEP: usize = 5;
/// The figures given of each spread: the middle, and what 95 and 99 percent are not above.
const PERCENTS: [f32; 3] = [50.0, 95.0, 99.0];

/// The frames drawn of one thing: when, and where.
type Frames = Vec<(f64, [f32; 3])>;

/// The figures of one kind of movement.
#[derive(Default)]
struct Figures {
    /// The pairs of a watcher and a thing watched.
    pairs: usize,
    views: usize,
    /// Views that brought a pose already seen, and poses no view showed.
    repeated: usize,
    lost: usize,
    /// Poses older than one shown before.
    disordered: usize,
    /// Between two new poses, and from a pose's sending to its view, in milliseconds.
    gaps: Vec<f32>,
    ages: Vec<f32>,
    /// How much further the pose's own time went than the view's, from view to view.
    uneven: Vec<f32>,
    /// Of the drawn thing: how far behind (milliseconds), off its path (metres), and how much
    /// its velocity changes from frame to frame beyond the true one's (metres a second).
    behind: Vec<f32>,
    off: Vec<f32>,
    jitter: Vec<f32>,
}

/// The value `percent` of `values` are not above.
fn percentile(values: &mut [f32], percent: f32) -> f32 {
    values.sort_by(f32::total_cmp);
    let last = values.len().saturating_sub(1) as f32;
    let at = (last * percent / 100.0).round() as usize;
    values.get(at).copied().unwrap_or(0.0)
}

/// A spread's figures as a JSON list ([`PERCENTS`]).
pub fn spread(values: &mut [f32]) -> String {
    let [middle, high, highest] = PERCENTS.map(|percent| percentile(values, percent));
    format!("[{middle:.3}, {high:.3}, {highest:.3}]")
}

/// Where in `sent` the pose at `at`, received at `ms`, was sent; none when nothing sent lately
/// is there, or two poses sent at different times are (it stood).
fn matched(sent: &[Sent], at: [f32; 3], ms: f64) -> Option<usize> {
    let start = sent.partition_point(|sent| sent.ms < ms - OLDEST);
    let end = sent.partition_point(|sent| sent.ms <= ms);
    let mut near = (start..end).filter(|index| distance(sent[*index].at, at) < SAME_PLACE);
    let found = near.next()?;
    near.next().is_none().then_some(found)
}

/// Where the thing `sent` tells of was at `ms`.
fn truth(sent: &[Sent], ms: f64) -> Option<[f32; 3]> {
    let next = sent.partition_point(|sent| sent.ms <= ms);
    let (a, b) = (sent.get(next.checked_sub(1)?)?, sent.get(next)?);
    let share = ((ms - a.ms) / (b.ms - a.ms)) as f32;
    Some([0, 1, 2].map(|axis| a.at[axis] + (b.at[axis] - a.at[axis]) * share))
}

/// Where a view has `subject`.
fn shown(update: &romevi_session::Update, subject: Subject) -> Option<[f32; 3]> {
    match subject {
        Subject::Player(id) => {
            let (_, pose) = update.players.iter().find(|(player, _)| *player == id)?;
            pose.map(|pose| pose.position())
        }
        Subject::Entity(id) => {
            let shared = update.entities.iter().find(|shared| shared.id == id)?;
            Some(shared.body.position)
        }
    }
}

/// Whether `subject` is what `watcher`'s own game moves: itself, or a thing it simulated at any
/// time. A game does not draw that from the server's views.
fn own(watcher: &Watcher, subject: Subject) -> bool {
    let simulated = |id| {
        let entities = watcher.views.iter().flat_map(|view| &view.update.entities);
        entities
            .filter(|shared| shared.id == id)
            .any(|shared| shared.simulator == Some(watcher.id))
    };
    match subject {
        Subject::Player(id) => id == watcher.id,
        Subject::Entity(id) => simulated(id),
    }
}

/// The poses of `subject` as `watcher` received them.
fn received(watcher: &Watcher, subject: Subject, sent: &[Sent], figures: &mut Figures) {
    /// The last pose shown: which, when it came, and its view's time.
    struct Last {
        index: usize,
        came: f64,
        time: u32,
    }
    let mut last: Option<Last> = None;
    for view in &watcher.views {
        let at = shown(&view.update, subject);
        let Some(index) = at.and_then(|at| matched(sent, at, view.ms)) else {
            last = None;
            continue;
        };
        figures.views += 1;
        figures.ages.push((view.ms - sent[index].ms) as f32);
        let time = view.update.time;
        let mut came = view.ms;
        if let Some(before) = last {
            let moved = sent[index].ms - sent[before.index].ms;
            let went = f64::from(time.wrapping_sub(before.time).cast_signed());
            figures.uneven.push((moved - went).abs() as f32);
            match index.cmp(&before.index) {
                std::cmp::Ordering::Less => figures.disordered += 1,
                std::cmp::Ordering::Equal => {
                    figures.repeated += 1;
                    // The gap goes on until a new pose comes.
                    came = before.came;
                }
                std::cmp::Ordering::Greater => {
                    figures.lost += index - before.index - 1;
                    figures.gaps.push((view.ms - before.came) as f32);
                }
            }
        }
        last = Some(Last { index, came, time });
    }
}

/// What a game draws of everything `watcher` received, frame by frame.
fn drawn(watcher: &Watcher) -> BTreeMap<Subject, Frames> {
    let mut frames: BTreeMap<Subject, Frames> = BTreeMap::new();
    let (Some(first), Some(last)) = (watcher.views.first(), watcher.views.last()) else {
        return frames;
    };
    let mut remotes = Remotes::default();
    let mut views = watcher.views.iter().peekable();
    let mut now = first.ms;
    while now < last.ms {
        while let Some(view) = views.next_if(|view| view.ms <= now) {
            let update = &view.update;
            remotes.receive(update.time, view.ms, &update.players, &update.entities);
        }
        if now >= first.ms + SETTLES {
            let players = remotes
                .poses(now)
                .into_iter()
                .map(|(id, pose)| (Subject::Player(id), pose.position()));
            let entities = remotes
                .entities(now, None)
                .into_iter()
                .map(|shared| (Subject::Entity(shared.id), shared.body.position));
            for (subject, at) in players.chain(entities) {
                frames.entry(subject).or_default().push((now, at));
            }
        }
        now += FRAME;
    }
    frames
}

/// How well `frames` follow `sent`.
fn follows(frames: &[(f64, [f32; 3])], sent: &[Sent], figures: &mut Figures) {
    let off_by = |ago: f64| -> Vec<f32> {
        let off = |(ms, at): &(f64, [f32; 3])| Some(distance(*at, truth(sent, ms - ago)?));
        frames.iter().filter_map(off).collect()
    };
    let mean = |off: &[f32]| off.iter().sum::<f32>() / off.len() as f32;
    let best = (0..LONGEST_BEHIND)
        .step_by(BEHIND_STEP)
        .map(|ago| (ago as f64, off_by(ago as f64)))
        .filter(|(_, off)| !off.is_empty())
        .min_by(|a, b| mean(&a.1).total_cmp(&mean(&b.1)));
    let Some((behind, off)) = best else {
        return;
    };
    figures.behind.push(behind as f32);
    figures.off.extend(off);
    let seconds = (FRAME / MILLIS) as f32;
    let velocity = |a: [f32; 3], b: [f32; 3]| [0, 1, 2].map(|axis| (b[axis] - a[axis]) / seconds);
    let change = |a, b, c| distance(velocity(a, b), velocity(b, c));
    for three in frames.windows(3) {
        let real = [0, 1, 2].map(|k| truth(sent, three[k].0 - behind));
        if let [Some(a), Some(b), Some(c)] = real {
            let drawn = change(three[0].1, three[1].1, three[2].1);
            figures.jitter.push((drawn - change(a, b, c)).abs());
        }
    }
}

/// The figures of every kind of movement, a JSON object each.
pub fn judge(record: &Record) -> Vec<String> {
    let mut sent = std::mem::take(&mut *record.sent.lock().expect("no bot panicked"));
    for (_, list) in sent.values_mut() {
        list.sort_by(|a, b| a.ms.total_cmp(&b.ms));
    }
    let watchers = std::mem::take(&mut *record.watchers.lock().expect("no bot panicked"));
    let mut all: BTreeMap<Kind, Figures> = BTreeMap::new();
    for watcher in &watchers {
        for (subject, frames) in drawn(watcher) {
            let Some((kind, list)) = sent.get(&subject).filter(|_| !own(watcher, subject)) else {
                continue;
            };
            let rides_in_it = watcher.car.map(Subject::Entity) == Some(subject);
            let kind = match kind {
                Kind::CarOutside if rides_in_it => Kind::CarInside,
                other => *other,
            };
            let figures = all.entry(kind).or_default();
            figures.pairs += 1;
            received(watcher, subject, list, figures);
            follows(&frames, list, figures);
        }
    }
    all.into_iter()
        .map(|(kind, figures)| told(kind, figures))
        .collect()
}

fn told(kind: Kind, mut of: Figures) -> String {
    let spreads = [
        ("gap_ms", &mut of.gaps),
        ("age_ms", &mut of.ages),
        ("uneven_ms", &mut of.uneven),
        ("drawn_behind_ms", &mut of.behind),
        ("drawn_off_m", &mut of.off),
        ("drawn_jitter", &mut of.jitter),
    ]
    .map(|(name, values)| format!("\"{name}\": {}", spread(values)))
    .join(", ");
    format!(
        "{{\"kind\": \"{kind:?}\", \"pairs\": {}, \"views\": {}, \"repeated\": {}, \
         \"lost\": {}, \"disordered\": {}, {spreads}}}",
        of.pairs, of.views, of.repeated, of.lost, of.disordered
    )
}
