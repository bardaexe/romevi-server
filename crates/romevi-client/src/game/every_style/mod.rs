// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-only
// Portions from ExtendedShops (https://github.com/iMex6K/ExtendedShops, commit 1e21ca9e),
// Copyright (c) 2026 iMex6K, under the GNU General Public License version 3.
// Changed by the ROME VI contributors, 2026 and 2027 (a change says whose ped it is).

//! Every style on every body, before the dresser (`crate::game::dress`): a look's styles that only
//! street people wear are brought into the kit store first ([`bring`]), then fitted to the body
//! that wears them (`romevi_game::every_style`), then the dresser puts the pieces on. Looks go
//! through here instead of straight to the dresser. A change to a dressed ped ([`change`]) goes
//! the same way and is handed to the dresser as a change.

mod bring;

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use romevi_game::every_style::{Request, body_of_model, store};
use romevi_game::outfit::{Guid, Source};
use serde_json::json;

use crate::game::dress::{Change, Dressed};
use crate::game::{Game, native};
use bring::{Bringer, Kits, Ready};

/// Frames between two looks at whether the people wearing fitted styles are still there (five
/// seconds at 60 frames a second).
const PEOPLE_EVERY: u64 = 300;

/// The bringer, and the people whose fitted styles are to be given back at the next step.
#[derive(Default)]
struct State {
    bringer: Bringer,
    let_go: Vec<Guid>,
    let_everyone_go: bool,
    frame: u64,
    /// The peds whose look is a change, once their styles are in.
    changes: BTreeMap<Guid, Change>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Dress `ped` (of `model`) in `pieces`, once their styles are in.
pub(crate) fn dress(ped: Guid, model: u64, pieces: &[u32], source: Source) {
    let mut state = state();
    state.let_go.retain(|&gone| gone != ped);
    state.changes.remove(&ped);
    state.bringer.dress(ped, model, pieces, source);
    crate::game::dress::forget(ped);
}

/// Change `ped` (of `model`, `source`'s: the preview person or the player's own), dressed
/// already, to `pieces`, once their styles are in ([`crate::game::dress::Dresser::change`]).
pub(crate) fn change(ped: Guid, model: u64, pieces: &[u32], change: Change, source: Source) {
    let mut state = state();
    state.let_go.retain(|&gone| gone != ped);
    state.changes.insert(ped, change);
    state.bringer.dress(ped, model, pieces, source);
    crate::game::dress::forget(ped);
}

/// Stop dressing `ped`; their styles get their own fit back.
pub(crate) fn forget(ped: Guid) {
    let mut state = state();
    state.bringer.forget(ped);
    state.changes.remove(&ped);
    state.let_go.push(ped);
    crate::game::dress::forget(ped);
}

/// Whether `ped` is waiting for their styles or being dressed.
pub(crate) fn busy(ped: Guid) -> bool {
    state().bringer.waiting(ped) || crate::game::dress::busy(ped)
}

/// The result for `ped`, once it is dressed.
pub(crate) fn take(ped: Guid) -> Option<Dressed> {
    crate::game::dress::take(ped)
}

/// Everything dropped (a seat taken back): outfits and fits given back at the next step.
pub(crate) fn clear() {
    let mut state = state();
    state.bringer.clear();
    state.changes.clear();
    state.let_go.clear();
    state.let_everyone_go = true;
    crate::game::dress::clear();
}

/// The game as bringing styles in reaches it, for one frame.
struct InGame<'a, 'b> {
    game: &'a Game<'b>,
}

impl Kits for InGame<'_, '_> {
    fn in_store(&mut self, kit: u32) -> Option<bool> {
        let category = self.game.int(native!("_GET_KIT_CATEGORY"), &[json!(kit)])?;
        Some(category != 0)
    }

    fn request(&mut self, model: u64) -> Option<Request> {
        // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
        unsafe { romevi_game::every_style::outfits::request(self.game.image(), model) }
    }

    fn release(&mut self, request: Request) {
        self.game.call(
            native!("_RELEASE_OUTFIT_REQUEST"),
            &[json!(request.low), json!(request.high)],
        );
    }

    fn live(&mut self, ped: Guid) -> bool {
        self.game.valid(ped)
    }
}

/// Once a frame, before the dresser's step: styles brought in, looks fitted and handed on.
pub(crate) fn step(game: &Game) {
    let image = game.image();
    let (ready, let_go, everyone, look_around) = {
        let mut state = state();
        state.frame = state.frame.saturating_add(1);
        let ready = state.bringer.step(&mut InGame { game });
        let let_go = std::mem::take(&mut state.let_go);
        let everyone = std::mem::take(&mut state.let_everyone_go);
        (
            ready,
            let_go,
            everyone,
            state.frame.is_multiple_of(PEOPLE_EVERY),
        )
    };
    // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
    unsafe {
        if everyone {
            store::release_all(image);
        }
        for ped in let_go {
            store::release(image, ped);
        }
        if look_around {
            for person in store::people() {
                if !game.valid(person) {
                    store::release(image, person);
                }
            }
        }
    }
    for look in ready {
        hand_on(game, look);
    }
}

/// A look whose styles are in: fitted to its body, then to the dresser.
fn hand_on(game: &Game, look: Ready) {
    let image = game.image();
    // SAFETY: `Game` is only made inside the script scope, in the framework's tick.
    unsafe {
        match body_of_model(look.model) {
            Some(body) => {
                let done = store::wear(image, look.ped, body, &look.pieces);
                if !done.fitted.is_empty() || !done.held.is_empty() {
                    tracing::info!(
                        "look: {:032X}: {} styles fitted to the {body:?} body, {} left as they are \
                         (worn by someone of the other body)",
                        look.ped,
                        done.fitted.len(),
                        done.held.len()
                    );
                }
            }
            None => store::release(image, look.ped),
        }
    }
    let change = state().changes.remove(&look.ped);
    match change {
        Some(change) => {
            crate::game::dress::change(look.ped, look.model, &look.pieces, &change, look.source);
        }
        None => crate::game::dress::dress(look.ped, look.model, &look.pieces, look.source),
    }
}
