// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later
// Changed by the ROME VI contributors, 2027: a change says whose ped it is.

//! The dresser: given a ped, its model and a list of pieces, make the ped drawn in exactly those
//! pieces, and say which the game refused. Its clothes come off first (by category, never the
//! body, face or hair), then each piece goes on through the one paced queue every ped shares
//! (`romevi_game::outfit::queue`: one call a frame, four frames apart on one ped, under the
//! game's own caps), then what landed is read back. One [`step`] a frame. A change to a ped
//! dressed already ([`Dresser::change`]) takes off only the categories it names and puts on only
//! the pieces it names, then reads back the whole look, and that what was to come off did. A
//! piece of a look with a colour key ([`colour`]) goes on in that colour; when the game has not
//! that colour for it, in its normal one, and it is told back as [`Dressed::plain`]. A change
//! says whose ped it is, the preview person's or the player's own, and the queue checks it as
//! for every piece.
//!
//! The rules follow SixM's `mods/sixm/src/outfit.rs` (`dress`, `step_queue`; GPL-3.0-or-later,
//! commit `8bb87d7b`), adapted for ROME VI in December 2026: SixM dresses a copy again and again
//! as its player's wardrobe changes; here a look is made once, and its result told. The game is
//! reached through [`Wardrobe`], so every rule is tested without it.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use romevi_game::outfit::{
    ApplyOutcome, ApplyStep, EnqueueResult, Guid, LANDING_TICKS, MetaPedItemQueue, MetaPedOps,
    PutOn, Source, Stripped,
};
use serde_json::json;

use crate::game::{Game, entity, native};

/// Frames between two readings of what a dressed ped wears while its pieces land.
pub(crate) const CHECK_EVERY: u64 = 10;
/// Pieces put on people made out of sight in one frame, all of them together.
const UNSEEN_PIECES: usize = 8;
/// Frames without another piece showing after which a person counts as dressed once the [`FIRST_PIECES`]
/// are on: what is missing then are pieces past the game's limit, which never come. Of 125 people, 9 in 10
/// had every piece they ever got after a quarter of a second. A face or a shirt that loads slowly is a
/// first piece, and is waited for.
const QUIET: u64 = 20;

/// The pieces of a look that go on ahead of the rest. The game keeps at most 24 pieces on one ped and looks
/// at that when a piece has been loaded, not when it is asked for: asked for together, small marks of the
/// skin that load at once take the places of the trousers.
const FIRST_PIECES: usize = 23;

/// What dressing a ped came to: `done` when the ped was there to the end (a build that cannot
/// dress counts as done, with every piece missing: the ped keeps its model's own look), the
/// pieces that are not on it, and the pieces on it in their normal colour because the game has
/// not the colour asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dressed {
    pub(crate) done: bool,
    pub(crate) missing: Vec<u32>,
    pub(crate) plain: Vec<u32>,
}

impl Dressed {
    /// The pieces the server is told are missing: those not on, then those not in their colour.
    pub(crate) fn told(&self) -> Vec<u32> {
        let mut told = self.missing.clone();
        told.extend(
            self.plain
                .iter()
                .filter(|piece| !self.missing.contains(piece)),
        );
        told
    }
}

/// The game, as dressing uses it.
pub(crate) trait Wardrobe {
    /// Whether this game build has the functions dressing needs.
    fn supported(&mut self) -> bool;
    /// The local player's ped.
    fn local(&mut self) -> Option<Guid>;
    fn live(&mut self, ped: Guid) -> bool;
    fn dead(&mut self, ped: Guid) -> bool;
    fn model(&mut self, ped: Guid) -> Option<u64>;
    /// Takes every piece of clothing off `ped`; with `may_go`, only the categories whose every
    /// piece is one of those.
    fn strip(&mut self, ped: Guid, may_go: Option<&[u32]>) -> Result<Stripped, String>;
    /// Asks for `item` on `ped`, in colour `variant` (none: its normal colour); `None` when the
    /// ped cannot be read.
    fn put_on(&mut self, ped: Guid, item: u32, variant: Option<u32>) -> Option<PutOn>;
    /// Whether `ped` wears `item`; `None` when it cannot be read.
    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool>;
}

/// One ped being dressed.
#[derive(Clone, Debug)]
struct Job {
    model: u64,
    /// The whole look, read back at the end.
    pieces: Vec<u32>,
    /// The pieces to put on: the whole look, or a change's.
    put: Vec<u32>,
    /// A change: the pieces whose categories may come off (none: every category of clothes).
    may_go: Option<Vec<u32>>,
    /// A change: the pieces that are to come off; still on, the change is not done.
    gone: Vec<u32>,
    source: Source,
    stripped: bool,
    /// The next piece to queue.
    next: usize,
    /// How far `put` may go before what went on is seen on the ped ([`Job::may_go_on`]).
    first: usize,
    /// First pieces did not come on, and the look was asked for once more.
    asked_again: bool,
    /// Pieces the game said it has not.
    refused: Vec<u32>,
    /// Pieces put on in their normal colour: the game has not the one asked for.
    plain: Vec<u32>,
    /// The frame it started, and the frame a piece last went on.
    started: u64,
    last_put: Option<u64>,
    /// How many pieces were missing when it was last read, and the frame that number changed.
    lacked: usize,
    changed: u64,
}

impl Job {
    /// A job that puts `put` on and reads `pieces` back, started at `frame`.
    fn new(model: u64, pieces: Vec<u32>, source: Source, put: Vec<u32>, frame: u64) -> Self {
        Self {
            model,
            pieces,
            first: FIRST_PIECES,
            asked_again: false,
            put,
            may_go: None,
            gone: Vec::new(),
            source,
            stripped: false,
            next: 0,
            refused: Vec::new(),
            plain: Vec::new(),
            started: frame,
            last_put: None,
            lacked: 0,
            changed: frame,
        }
    }

    /// From the clothes off on once more, at `frame`: nobody sees this ped yet, and it lacks first pieces.
    fn start_over(&mut self, frame: u64) {
        let put = std::mem::take(&mut self.put);
        let pieces = std::mem::take(&mut self.pieces);
        *self = Self::new(self.model, pieces, self.source, put, frame);
        self.asked_again = true;
    }

    /// Whether the rest of the look may follow the first pieces at `frame`: they are on, or nothing more
    /// of them shows (a piece whose place a later one took never does). When none of them came on, all are
    /// asked for once more, in their order.
    fn may_go_on(&mut self, wardrobe: &mut impl Wardrobe, ped: Guid, frame: u64) -> bool {
        let since = self.last_put.unwrap_or(self.started);
        let waited = frame.saturating_sub(since);
        if waited == 0 || !waited.is_multiple_of(CHECK_EVERY) {
            return false;
        }
        let first = &self.put[..self.next];
        let late = first
            .iter()
            .filter(|&&piece| wardrobe.wearing(ped, piece) == Some(false))
            .count();
        if late != self.lacked {
            (self.lacked, self.changed) = (late, frame);
        }
        if late > 0 && frame.saturating_sub(self.changed.max(since)) < LANDING_TICKS {
            return false;
        }
        if late == first.len() && !self.asked_again {
            (self.asked_again, self.next) = (true, 0);
        } else {
            self.first = self.put.len();
        }
        true
    }
}

/// Every ped being dressed, the queue they share, and the results not taken yet.
#[derive(Debug, Default)]
pub(crate) struct Dresser {
    queue: MetaPedItemQueue,
    frame: u64,
    jobs: BTreeMap<Guid, Job>,
    finished: BTreeMap<Guid, Dressed>,
    /// The colour keys of each ped's look: `(piece, key)`.
    colours: BTreeMap<Guid, Vec<(u32, u32)>>,
}

/// The queue's view of the game: the wardrobe, which peds are whose, the colours wanted, and the
/// pieces put on in their normal colour instead.
struct Ops<'a, W: Wardrobe> {
    wardrobe: &'a mut W,
    jobs: &'a BTreeMap<Guid, Job>,
    colours: &'a BTreeMap<Guid, Vec<(u32, u32)>>,
    plain: Vec<(Guid, u32)>,
}

impl<W: Wardrobe> MetaPedOps for Ops<'_, W> {
    fn is_local_player(&mut self, ped: Guid) -> bool {
        self.wardrobe.local() == Some(ped)
    }

    fn is_stand_in(&mut self, ped: Guid, expected_model: u64) -> bool {
        self.jobs
            .get(&ped)
            .is_some_and(|job| job.source == Source::Other && job.model == expected_model)
    }

    fn is_preview(&mut self, ped: Guid) -> bool {
        self.jobs
            .get(&ped)
            .is_some_and(|job| job.source == Source::Preview || job.source.unseen())
    }

    fn is_ped_live(&mut self, ped: Guid) -> bool {
        self.wardrobe.live(ped)
    }

    fn is_dead(&mut self, ped: Guid) -> bool {
        self.wardrobe.dead(ped)
    }

    fn model_changing(&mut self) -> bool {
        false
    }

    fn ped_model(&mut self, ped: Guid) -> Option<u64> {
        self.wardrobe.model(ped)
    }

    fn put_on(&mut self, ped: Guid, item: u32, _keyed: Option<(u32, u32)>) -> bool {
        let variant = self.colours.get(&ped).and_then(|colours| {
            colours
                .iter()
                .find(|(piece, _)| *piece == item)
                .map(|(_, key)| *key)
        });
        match self.wardrobe.put_on(ped, item, variant) {
            Some(PutOn::Asked) => true,
            Some(PutOn::Plain) => {
                self.plain.push((ped, item));
                true
            }
            Some(PutOn::Refused) | None => false,
        }
    }
}

impl Dresser {
    /// Dress `ped` (of `model`) in `pieces`, from scratch: what it was being dressed in before
    /// is dropped. `source` says whose ped it is (the queue checks it again before each piece).
    pub(crate) fn dress(&mut self, ped: Guid, model: u64, pieces: &[u32], source: Source) {
        let pieces = unique(pieces);
        let job = Job::new(model, pieces.clone(), source, pieces, self.frame);
        self.start(ped, job);
    }

    /// Change `ped`, dressed already, to `pieces`: only the categories whose every piece is in
    /// `may_go` come off, only `put` goes on, and `gone` must be off at the end (else the change
    /// is not done). `source` says whose ped it is: the preview person, or the player's own.
    /// What it was being dressed in before is dropped.
    pub(crate) fn change(
        &mut self,
        ped: Guid,
        model: u64,
        pieces: &[u32],
        change: &Change,
        source: Source,
    ) {
        let mut job = Job::new(
            model,
            unique(pieces),
            source,
            unique(&change.put),
            self.frame,
        );
        job.may_go = Some(change.may_go.clone());
        job.gone = change.gone.clone();
        self.start(ped, job);
    }

    fn start(&mut self, ped: Guid, job: Job) {
        self.queue.cancel_ped(ped);
        self.finished.remove(&ped);
        self.jobs.insert(ped, job);
    }

    /// The colour keys `(piece, key)` of the look `ped` is dressed in from now (none: every piece
    /// in its normal colour), until it is forgotten.
    pub(crate) fn colour(&mut self, ped: Guid, colours: &[(u32, u32)]) {
        if colours.is_empty() {
            self.colours.remove(&ped);
        } else {
            self.colours.insert(ped, colours.to_vec());
        }
    }

    /// Stop dressing `ped` and forget its result and its colours.
    pub(crate) fn forget(&mut self, ped: Guid) {
        self.queue.cancel_ped(ped);
        self.jobs.remove(&ped);
        self.finished.remove(&ped);
        self.colours.remove(&ped);
    }

    /// Whether `ped` is being dressed.
    pub(crate) fn busy(&self, ped: Guid) -> bool {
        self.jobs.contains_key(&ped)
    }

    /// The result for `ped`, once, when it is dressed.
    pub(crate) fn take(&mut self, ped: Guid) -> Option<Dressed> {
        self.finished.remove(&ped)
    }

    /// Everything dropped (a seat taken back).
    pub(crate) fn clear(&mut self) {
        self.queue.clear();
        self.jobs.clear();
        self.finished.clear();
        self.colours.clear();
    }

    /// One frame: clothes off where they have not come off yet, pieces queued, at most one put
    /// on, and the peds whose pieces landed read back. The peds finished this frame.
    pub(crate) fn step(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        self.frame = self.frame.saturating_add(1);
        if self.jobs.is_empty() {
            return Vec::new();
        }
        if !wardrobe.supported() {
            let peds: Vec<Guid> = self.jobs.keys().copied().collect();
            return peds
                .into_iter()
                .map(|ped| {
                    let missing = self.jobs.get(&ped).map(|job| job.pieces.clone());
                    self.finish(
                        ped,
                        Dressed {
                            done: true,
                            missing: missing.unwrap_or_default(),
                            plain: Vec::new(),
                        },
                    )
                })
                .collect();
        }
        let mut ended = self.prepare(wardrobe);
        ended.extend(self.commit(wardrobe));
        ended.extend(self.read_back(wardrobe));
        ended
    }

    /// Clothes off once per job, then as many pieces queued as the caps let in.
    fn prepare(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        let mut failed = Vec::new();
        for (&ped, job) in &mut self.jobs {
            if !job.stripped {
                job.stripped = true;
                // A change that takes nothing off strips nothing, and a look without pieces is
                // the model as the game makes it: its own clothes stay on.
                let nothing_off = job
                    .may_go
                    .as_ref()
                    .map_or(job.pieces.is_empty(), Vec::is_empty);
                let stripped = (!nothing_off).then(|| wardrobe.strip(ped, job.may_go.as_deref()));
                match stripped {
                    None => {}
                    Some(Ok(stripped)) => tracing::info!(
                        "look: {ped:032X}: {} kinds of clothing taken off, {} kept",
                        stripped.off,
                        stripped.kept
                    ),
                    Some(Err(why)) => {
                        tracing::info!("look: {ped:032X}: no clothes taken off ({why})");
                        if job.may_go.is_some() {
                            failed.push(ped);
                            continue;
                        }
                    }
                }
            }
            let waits = job.next == job.first && job.next < job.put.len();
            if waits
                && (self.queue.pending_for_ped(ped) > 0
                    || !job.may_go_on(wardrobe, ped, self.frame))
            {
                continue;
            }
            let upto = job.first.min(job.put.len());
            while job.next < upto {
                let piece = job.put[job.next];
                let queued = match job.source {
                    Source::Other => self.queue.enqueue(ped, job.model, piece, None),
                    Source::Own => self.queue.enqueue_own(ped, job.model, piece, None),
                    Source::Preview => self.queue.enqueue_preview(ped, job.model, piece, None),
                    unseen => (self.queue).enqueue_unseen(unseen, ped, job.model, piece, None),
                };
                match queued {
                    EnqueueResult::Queued | EnqueueResult::Duplicate => job.next += 1,
                    EnqueueResult::Invalid => {
                        job.refused.push(piece);
                        job.next += 1;
                    }
                    EnqueueResult::PedLimitReached | EnqueueResult::GlobalLimitReached => break,
                }
            }
        }
        failed
            .into_iter()
            .map(|ped| {
                let missing = self.jobs.get(&ped).map(|job| job.pieces.clone());
                self.finish(
                    ped,
                    Dressed {
                        done: false,
                        missing: missing.unwrap_or_default(),
                        plain: Vec::new(),
                    },
                )
            })
            .collect()
    }

    /// The queue's one step this frame, and the pieces of those made to be photographed; a ped
    /// it gave up on is finished, not done.
    fn commit(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        let frame = self.frame;
        let (steps, plain) = {
            let mut ops = Ops {
                wardrobe,
                jobs: &self.jobs,
                colours: &self.colours,
                plain: Vec::new(),
            };
            let mut steps: Vec<ApplyStep> = self.queue.step(frame, &mut ops).into_iter().collect();
            for _ in 0..UNSEEN_PIECES {
                let Some(step) = self.queue.step_unseen(frame, &mut ops) else {
                    break;
                };
                steps.push(step);
            }
            (steps, ops.plain)
        };
        for (ped, piece) in plain {
            if let Some(job) = self.jobs.get_mut(&ped) {
                job.plain.push(piece);
            }
        }
        steps
            .into_iter()
            .flat_map(|step| self.stepped(step, frame))
            .collect()
    }

    /// What became of one piece; a ped the queue gave up on is finished, not done.
    fn stepped(&mut self, step: ApplyStep, frame: u64) -> Vec<(Guid, Dressed)> {
        let Some(job) = self.jobs.get_mut(&step.ped) else {
            return Vec::new();
        };
        match step.outcome {
            ApplyOutcome::Applied => job.last_put = Some(frame),
            ApplyOutcome::Rejected => job.refused.push(step.item),
            ApplyOutcome::PedGone
            | ApplyOutcome::LocalPlayerBlocked
            | ApplyOutcome::IdentityMismatch
            | ApplyOutcome::NotAlive
            | ApplyOutcome::ModelChanging => {
                tracing::info!(
                    "look: {:032X}: dressing stopped ({:?})",
                    step.ped,
                    step.outcome
                );
                let missing = job.pieces.clone();
                return vec![self.finish(
                    step.ped,
                    Dressed {
                        done: false,
                        missing,
                        plain: Vec::new(),
                    },
                )];
            }
        }
        Vec::new()
    }

    /// The peds whose every piece went to the game: read back every [`CHECK_EVERY`] frames;
    /// done when all are on, or [`LANDING_TICKS`] after the last went on or showed, with what is not. One
    /// nobody sees yet starts over once when first pieces are not on. One whose first pieces are on is done
    /// as soon as nothing more shows ([`QUIET`]).
    fn read_back(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        let frame = self.frame;
        let mut ended = Vec::new();
        let waiting: Vec<Guid> = self
            .jobs
            .iter()
            .filter(|(ped, job)| {
                job.next >= job.put.len() && self.queue.pending_for_ped(**ped) == 0
            })
            .map(|(ped, _)| *ped)
            .collect();
        for ped in waiting {
            let Some(job) = self.jobs.get_mut(&ped) else {
                continue;
            };
            let since = job.last_put.unwrap_or(job.started);
            let landed = frame.saturating_sub(job.changed.max(since)) >= LANDING_TICKS;
            if !landed && frame.saturating_sub(since) % CHECK_EVERY != 0 {
                continue;
            }
            if !wardrobe.live(ped) {
                let missing = job.pieces.clone();
                ended.push(self.finish(
                    ped,
                    Dressed {
                        done: false,
                        missing,
                        plain: Vec::new(),
                    },
                ));
                continue;
            }
            // A piece the game cannot be asked about is counted missing, but not waited for:
            // waiting would not tell more.
            let mut missing = job.refused.clone();
            let mut unknown = 0;
            for &piece in &job.pieces {
                if missing.contains(&piece) {
                    continue;
                }
                match wardrobe.wearing(ped, piece) {
                    Some(true) => {}
                    Some(false) => missing.push(piece),
                    None => {
                        missing.push(piece);
                        unknown += 1;
                    }
                }
            }
            let still_on = job
                .gone
                .iter()
                .any(|&piece| wardrobe.wearing(ped, piece) == Some(true));
            let settled = missing.len() == job.refused.len() + unknown && !still_on;
            if missing.len() != job.lacked {
                (job.lacked, job.changed) = (missing.len(), frame);
            }
            let first = &job.put[..job.put.len().min(FIRST_PIECES)];
            let lacks_first = first
                .iter()
                .any(|piece| missing.contains(piece) && !job.refused.contains(piece));
            let quiet =
                !lacks_first && !still_on && frame.saturating_sub(job.changed.max(since)) >= QUIET;
            if landed && lacks_first && job.source.unseen() && !job.asked_again {
                job.start_over(frame);
                continue;
            }
            if landed || settled || quiet {
                let plain = job
                    .plain
                    .iter()
                    .copied()
                    .filter(|piece| !missing.contains(piece))
                    .collect();
                ended.push(self.finish(
                    ped,
                    Dressed {
                        done: !still_on,
                        missing,
                        plain,
                    },
                ));
            }
        }
        ended
    }

    /// `ped` is finished with `dressed`: told in the log, kept for [`Dresser::take`].
    fn finish(&mut self, ped: Guid, dressed: Dressed) -> (Guid, Dressed) {
        self.queue.cancel_ped(ped);
        let wanted = self.jobs.remove(&ped).map_or(0, |job| job.pieces.len());
        let hex = |pieces: &[u32]| -> String {
            let words: Vec<String> = pieces.iter().map(|piece| format!("{piece:08X}")).collect();
            words.join(" ")
        };
        let (missing, plain) = (hex(&dressed.missing), hex(&dressed.plain));
        tracing::info!(
            "look: {ped:032X}: {} ({} of {wanted} pieces on{}{}{}{})",
            if dressed.done {
                "dressed"
            } else {
                "not dressed"
            },
            wanted.saturating_sub(dressed.missing.len()),
            if missing.is_empty() { "" } else { "; missing " },
            missing,
            if plain.is_empty() {
                ""
            } else {
                "; in their normal colour "
            },
            plain
        );
        self.finished.insert(ped, dressed.clone());
        (ped, dressed)
    }
}

/// What changes a dressed ped: the pieces whose categories may come off, the pieces to put on,
/// and the pieces that are to be off at the end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) may_go: Vec<u32>,
    pub(crate) put: Vec<u32>,
    pub(crate) gone: Vec<u32>,
}

/// `pieces` without repeats, in their order.
fn unique(pieces: &[u32]) -> Vec<u32> {
    let mut unique: Vec<u32> = Vec::with_capacity(pieces.len());
    for &piece in pieces {
        if !unique.contains(&piece) {
            unique.push(piece);
        }
    }
    unique
}

/// The one dresser of this game.
static DRESSER: LazyLock<Mutex<Dresser>> = LazyLock::new(Mutex::default);

fn dresser() -> std::sync::MutexGuard<'static, Dresser> {
    DRESSER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Dress `ped` in `pieces` ([`Dresser::dress`]).
pub(crate) fn dress(ped: Guid, model: u64, pieces: &[u32], source: Source) {
    dresser().dress(ped, model, pieces, source);
}

/// The colours of the look `ped` is dressed in ([`Dresser::colour`]).
pub(crate) fn colour(ped: Guid, colours: &[(u32, u32)]) {
    dresser().colour(ped, colours);
}

/// Change `ped`, dressed already, as `source`'s ([`Dresser::change`]).
pub(crate) fn change(ped: Guid, model: u64, pieces: &[u32], change: &Change, source: Source) {
    dresser().change(ped, model, pieces, change, source);
}

/// Stop dressing `ped` ([`Dresser::forget`]).
pub(crate) fn forget(ped: Guid) {
    dresser().forget(ped);
}

/// Whether `ped` is being dressed.
pub(crate) fn busy(ped: Guid) -> bool {
    dresser().busy(ped)
}

/// The result for `ped`, once it is dressed.
pub(crate) fn take(ped: Guid) -> Option<Dressed> {
    dresser().take(ped)
}

/// Everything dropped (a seat taken back).
pub(crate) fn clear() {
    dresser().clear();
}

/// The game as the dresser reaches it, for one frame.
struct InGame<'a, 'b> {
    game: &'a Game<'b>,
}

impl Wardrobe for InGame<'_, '_> {
    fn supported(&mut self) -> bool {
        romevi_game::outfit::supported(self.game.image())
    }

    fn local(&mut self) -> Option<Guid> {
        u128::from_str_radix(self.game.ped()?.as_str()?, 16).ok()
    }

    fn live(&mut self, ped: Guid) -> bool {
        self.game.valid(ped)
    }

    fn dead(&mut self, ped: Guid) -> bool {
        self.game.bool(native!("IS_ENTITY_DEAD"), &[entity(ped)])
    }

    fn model(&mut self, ped: Guid) -> Option<u64> {
        let model = self.game.int(native!("GET_ENTITY_MODEL"), &[entity(ped)])? as u64;
        (model != 0).then_some(model)
    }

    fn strip(&mut self, ped: Guid, may_go: Option<&[u32]>) -> Result<Stripped, String> {
        // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
        unsafe { romevi_game::outfit::strip(self.game.image(), ped, may_go) }
    }

    fn put_on(&mut self, ped: Guid, item: u32, variant: Option<u32>) -> Option<PutOn> {
        // SAFETY: as above.
        unsafe { romevi_game::outfit::put_on(self.game.image(), ped, item, variant) }
    }

    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool> {
        let answer = self.game.call(
            native!("IS_META_PED_USING_COMPONENT"),
            &[entity(ped), json!(item)],
        );
        let told = answer.and_then(|answer| answer.first()?.as_bool());
        if told == Some(true) {
            return told;
        }
        // The native can say no of a piece the person is drawn in.
        let drawn = worn(self.game, ped);
        drawn.map_or(told, |all| {
            Some(all.iter().any(|&(piece, _)| piece == item))
        })
    }
}

/// What `ped` is drawn in now, as (piece, category); none when it cannot be read.
pub(crate) fn worn(game: &Game, ped: Guid) -> Option<Vec<(u32, u32)>> {
    // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
    unsafe { romevi_game::outfit::drawn(game.image(), ped) }
}

/// Whether `ped` has the parts its model starts from: without them its body is never drawn. `None` when
/// it cannot be read.
pub(crate) fn whole(game: &Game, ped: Guid) -> Option<bool> {
    // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
    unsafe { romevi_game::outfit::whole(game.image(), ped) }
}

/// Once a frame: the dresser's step in this game.
pub(crate) fn step(game: &Game) {
    let mut dresser = dresser();
    if dresser.jobs.is_empty() {
        return;
    }
    dresser.step(&mut InGame { game });
}

#[cfg(test)]
#[path = "dress_tests.rs"]
mod tests;
