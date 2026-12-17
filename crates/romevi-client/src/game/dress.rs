// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dresser: given a ped, its model and a list of pieces, make the ped drawn in exactly those
//! pieces, and say which the game refused. Its clothes come off first (by category, never the
//! body, face or hair), then each piece goes on through the one paced queue every ped shares
//! (`romevi_game::outfit::queue`: one call a frame, four frames apart on one ped, under the
//! game's own caps), then what landed is read back. One [`step`] a frame.
//!
//! The rules follow SixM's `mods/sixm/src/outfit.rs` (`dress`, `step_queue`; GPL-3.0-or-later,
//! commit `8bb87d7b`), adapted for ROME VI in December 2026: SixM dresses a copy again and again
//! as its player's wardrobe changes; here a look is made once, and its result told. The game is
//! reached through [`Wardrobe`], so every rule is tested without it.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use romevi_game::outfit::{
    ApplyOutcome, EnqueueResult, Guid, LANDING_TICKS, MetaPedItemQueue, MetaPedOps, PutOn, Source,
    Stripped,
};
use serde_json::json;

use crate::game::{Game, entity, native};

/// Frames between two readings of what a dressed ped wears while its pieces land.
pub(crate) const CHECK_EVERY: u64 = 10;

/// What dressing a ped came to: `done` when the ped was there to the end (a build that cannot
/// dress counts as done, with every piece missing: the ped keeps its model's own look), and the
/// pieces that are not on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dressed {
    pub(crate) done: bool,
    pub(crate) missing: Vec<u32>,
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
    /// Takes every piece of clothing off `ped`.
    fn strip(&mut self, ped: Guid) -> Result<Stripped, String>;
    /// Asks for `item` on `ped`; `None` when the ped cannot be read.
    fn put_on(&mut self, ped: Guid, item: u32) -> Option<PutOn>;
    /// Whether `ped` wears `item`; `None` when it cannot be read.
    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool>;
}

/// One ped being dressed.
#[derive(Clone, Debug)]
struct Job {
    model: u64,
    pieces: Vec<u32>,
    source: Source,
    stripped: bool,
    /// The next piece to queue.
    next: usize,
    /// Pieces the game said it has not.
    refused: Vec<u32>,
    /// The frame it started, and the frame a piece last went on.
    started: u64,
    last_put: Option<u64>,
}

/// Every ped being dressed, the queue they share, and the results not taken yet.
#[derive(Debug, Default)]
pub(crate) struct Dresser {
    queue: MetaPedItemQueue,
    frame: u64,
    jobs: BTreeMap<Guid, Job>,
    finished: BTreeMap<Guid, Dressed>,
}

/// The queue's view of the game: the wardrobe, and which peds are whose.
struct Ops<'a, W: Wardrobe> {
    wardrobe: &'a mut W,
    jobs: &'a BTreeMap<Guid, Job>,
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
            .is_some_and(|job| job.source == Source::Preview)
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
        self.wardrobe.put_on(ped, item) == Some(PutOn::Asked)
    }
}

impl Dresser {
    /// Dress `ped` (of `model`) in `pieces`, from scratch: what it was being dressed in before
    /// is dropped. `source` says whose ped it is (the queue checks it again before each piece).
    pub(crate) fn dress(&mut self, ped: Guid, model: u64, pieces: &[u32], source: Source) {
        self.queue.cancel_ped(ped);
        self.finished.remove(&ped);
        let mut unique: Vec<u32> = Vec::with_capacity(pieces.len());
        for &piece in pieces {
            if !unique.contains(&piece) {
                unique.push(piece);
            }
        }
        self.jobs.insert(
            ped,
            Job {
                model,
                pieces: unique,
                source,
                stripped: false,
                next: 0,
                refused: Vec::new(),
                started: self.frame,
                last_put: None,
            },
        );
    }

    /// Stop dressing `ped` and forget its result.
    pub(crate) fn forget(&mut self, ped: Guid) {
        self.queue.cancel_ped(ped);
        self.jobs.remove(&ped);
        self.finished.remove(&ped);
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
                        },
                    )
                })
                .collect();
        }
        self.prepare(wardrobe);
        let mut ended = self.commit(wardrobe);
        ended.extend(self.read_back(wardrobe));
        ended
    }

    /// Clothes off once per job, then as many pieces queued as the caps let in.
    fn prepare(&mut self, wardrobe: &mut impl Wardrobe) {
        for (&ped, job) in &mut self.jobs {
            if !job.stripped {
                job.stripped = true;
                match wardrobe.strip(ped) {
                    Ok(stripped) => tracing::info!(
                        "look: {ped:032X}: {} kinds of clothing taken off, {} kept",
                        stripped.off,
                        stripped.kept
                    ),
                    Err(why) => tracing::info!("look: {ped:032X}: no clothes taken off ({why})"),
                }
            }
            while let Some(&piece) = job.pieces.get(job.next) {
                let queued = match job.source {
                    Source::Other => self.queue.enqueue(ped, job.model, piece, None),
                    Source::Own => self.queue.enqueue_own(ped, job.model, piece, None),
                    Source::Preview => self.queue.enqueue_preview(ped, job.model, piece, None),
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
    }

    /// The queue's one step this frame; a ped it gave up on is finished, not done.
    fn commit(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        let frame = self.frame;
        let step = {
            let mut ops = Ops {
                wardrobe,
                jobs: &self.jobs,
            };
            self.queue.step(frame, &mut ops)
        };
        let Some(step) = step else {
            return Vec::new();
        };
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
                    },
                )];
            }
        }
        Vec::new()
    }

    /// The peds whose every piece went to the game: read back every [`CHECK_EVERY`] frames;
    /// done when all are on, or [`LANDING_TICKS`] after the last went on, with what is not.
    fn read_back(&mut self, wardrobe: &mut impl Wardrobe) -> Vec<(Guid, Dressed)> {
        let frame = self.frame;
        let mut ended = Vec::new();
        let waiting: Vec<Guid> = self
            .jobs
            .iter()
            .filter(|(ped, job)| {
                job.next >= job.pieces.len() && self.queue.pending_for_ped(**ped) == 0
            })
            .map(|(ped, _)| *ped)
            .collect();
        for ped in waiting {
            let Some(job) = self.jobs.get(&ped) else {
                continue;
            };
            let since = job.last_put.unwrap_or(job.started);
            let landed = frame.saturating_sub(since) >= LANDING_TICKS;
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
                    },
                ));
                continue;
            }
            let mut missing = job.refused.clone();
            for &piece in &job.pieces {
                if !missing.contains(&piece) && wardrobe.wearing(ped, piece) != Some(true) {
                    missing.push(piece);
                }
            }
            let refused = job.refused.len();
            if landed || missing.len() == refused {
                ended.push(self.finish(
                    ped,
                    Dressed {
                        done: true,
                        missing,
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
        let missing: Vec<String> = dressed
            .missing
            .iter()
            .map(|piece| format!("{piece:08X}"))
            .collect();
        tracing::info!(
            "look: {ped:032X}: {} ({} of {wanted} pieces on{}{})",
            if dressed.done {
                "dressed"
            } else {
                "not dressed"
            },
            wanted.saturating_sub(dressed.missing.len()),
            if missing.is_empty() { "" } else { "; missing " },
            missing.join(" ")
        );
        self.finished.insert(ped, dressed.clone());
        (ped, dressed)
    }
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

    fn strip(&mut self, ped: Guid) -> Result<Stripped, String> {
        // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
        unsafe { romevi_game::outfit::strip(self.game.image(), ped, None) }
    }

    fn put_on(&mut self, ped: Guid, item: u32) -> Option<PutOn> {
        // SAFETY: as above.
        unsafe { romevi_game::outfit::put_on(self.game.image(), ped, item) }
    }

    fn wearing(&mut self, ped: Guid, item: u32) -> Option<bool> {
        let answer = self.game.call(
            native!("IS_META_PED_USING_COMPONENT"),
            &[entity(ped), json!(item)],
        )?;
        answer.first()?.as_bool()
    }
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
