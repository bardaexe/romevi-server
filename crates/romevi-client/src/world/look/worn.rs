// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What other people wear: a stand-in in its player's look, a copy of a shared ped in its skin. Whoever
//! wears none yet is dressed as they are. Whoever wears one already keeps it on until somebody in the new
//! one takes their place ([`super::successor`]).

use romevi_game::outfit::Source;
use romevi_session::Look;

use crate::game::{dress, every_style, height};

/// What somebody is dressed in: the ped and the look.
pub(crate) type Worn = Option<(u128, Look)>;

/// What is done about somebody's look.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Dressing {
    /// Nothing to do.
    Keep,
    /// They are dressed in this look.
    Dress(Look),
    /// Only their height changed: they are dressed already.
    Resize(Look),
    /// They wear another look: somebody in this one takes their place. A look with neither pieces nor
    /// height is their model's own.
    Change(Look),
}

/// For `ped` of `model`, dressed in `worn`, who is to be drawn in `look` (none: their model's own).
fn dressing(ped: u128, model: u64, worn: &Worn, look: Option<&Look>) -> Dressing {
    let on = worn
        .as_ref()
        .filter(|(dressed, _)| *dressed == ped)
        .map(|(_, on)| on);
    match (look, on) {
        // The model first: a stand-in follows its player's and is dressed after; a shared ped's skin is
        // of its own model.
        (Some(wanted), _) if wanted.model != model => Dressing::Keep,
        (Some(wanted), Some(on)) if on == wanted => Dressing::Keep,
        // The game gives nobody their model's own height back.
        (Some(wanted), Some(on))
            if wanted.height != 0 && on.clone().with_height(wanted.height) == *wanted =>
        {
            Dressing::Resize(wanted.clone())
        }
        (Some(wanted), Some(_)) => Dressing::Change(wanted.clone()),
        (Some(wanted), None) => Dressing::Dress(wanted.clone()),
        (None, Some(_)) => Dressing::Change(Look::new(model, Vec::new())),
        (None, None) => Dressing::Keep,
    }
}

/// `ped` of `model` is to be drawn in `look`: dressed now, when they wear none yet. The look somebody is to
/// take their place in, when they do. `name`: who they are, for the log.
pub(crate) fn wear(
    name: &dyn Fn() -> String,
    (ped, model): (u128, u64),
    worn: &mut Worn,
    look: Option<&Look>,
) -> Option<Look> {
    match dressing(ped, model, worn, look) {
        Dressing::Keep => {}
        Dressing::Dress(look) => put_on(name, ped, look, worn),
        Dressing::Resize(look) => {
            height::give(ped, look.height);
            *worn = Some((ped, look));
        }
        Dressing::Change(look) => return Some(look),
    }
    None
}

/// `look` is put on `ped` as they are.
pub(crate) fn put_on(name: &dyn Fn() -> String, ped: u128, look: Look, worn: &mut Worn) {
    tracing::info!(
        "look: {}: dressing it in its look ({} pieces)",
        name(),
        look.pieces.len()
    );
    // A look with a height only: the model's own clothes stay on.
    if !look.pieces.is_empty() {
        every_style::dress(ped, look.model, &look.pieces, Source::Other);
        dress::colour(ped, &look.variants);
    }
    height::give(ped, look.height);
    *worn = made_in(ped, look);
}

/// What `ped`, made in `look`, wears.
pub(crate) fn made_in(ped: u128, look: Look) -> Worn {
    (!look.is_plain()).then_some((ped, look))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PED: u128 = 5;
    const MODEL: u64 = 0x1234;

    #[test]
    fn whoever_wears_none_is_dressed_and_somebody_else_comes_in_the_next_one() {
        let look = Look::new(MODEL, vec![1, 2]);
        let dress = Dressing::Dress(look.clone());
        assert_eq!(dressing(PED, MODEL, &None, Some(&look)), dress);
        let worn = Some((PED, look.clone()));
        assert_eq!(dressing(PED, MODEL, &worn, Some(&look)), Dressing::Keep);
        // Made again: another ped, who wears nothing yet.
        assert_eq!(dressing(PED + 1, MODEL, &worn, Some(&look)), dress);
        for other in [
            Look::new(MODEL, vec![3]),
            Look::with_variants(MODEL, vec![1, 2], vec![(2, 9)]),
            Look::new(MODEL, vec![3]).with_height(162),
        ] {
            assert_eq!(
                dressing(PED, MODEL, &worn, Some(&other)),
                Dressing::Change(other)
            );
        }
    }

    #[test]
    fn a_look_of_another_model_waits_for_the_model() {
        let look = Look::new(MODEL, vec![1, 2]);
        assert_eq!(dressing(PED, MODEL + 1, &None, Some(&look)), Dressing::Keep);
    }

    #[test]
    fn a_look_or_a_height_taken_away_takes_somebody_else() {
        let look = Look::new(MODEL, vec![1, 2]);
        let worn = Some((PED, look.clone()));
        let own = Look::new(MODEL, vec![]);
        assert_eq!(
            dressing(PED, MODEL, &worn, None),
            Dressing::Change(own.clone())
        );
        assert_eq!(made_in(PED, own), None);
        assert_eq!(dressing(PED, MODEL, &None, None), Dressing::Keep);
        // Another height alone is given as they are; their own cannot be.
        let tall = look.clone().with_height(187);
        assert_eq!(
            dressing(PED, MODEL, &worn, Some(&tall)),
            Dressing::Resize(tall.clone())
        );
        let worn = made_in(PED, tall);
        assert_eq!(
            dressing(PED, MODEL, &worn, Some(&look)),
            Dressing::Change(look)
        );
    }
}
