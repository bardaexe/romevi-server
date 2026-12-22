// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's look orders for this game, read on the session thread, and the answers to send.
//! The newest order of each kind wins: one replaced before it was carried out is answered as not
//! made, so the script that asked for it hears.

use std::sync::Mutex;

use romevi_session::packet::ToServer;

/// A look to be made: a model, its pieces and their colours (`(piece, key)`, for the pieces not
/// in their normal one) and its height in centimetres (0: the model's own); model 0 is the game's
/// own character.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wanted {
    pub(crate) token: u32,
    pub(crate) model: u64,
    pub(crate) pieces: Vec<u32>,
    pub(crate) variants: Vec<(u32, u32)>,
    pub(crate) height: u16,
}

/// A preview person to show: a look at a place, facing `heading` (radians).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shown {
    pub(crate) look: Wanted,
    pub(crate) position: [f32; 3],
    pub(crate) heading: f32,
}

/// What the session thread left for the next frame.
#[derive(Debug, Default)]
pub(super) struct Inbox {
    pub(super) become_look: Option<Wanted>,
    pub(super) preview: Option<Shown>,
    pub(super) answers: Vec<ToServer>,
}

pub(super) static INBOX: Mutex<Inbox> = Mutex::new(Inbox {
    become_look: None,
    preview: None,
    answers: Vec::new(),
});

/// The most answers kept for the session thread (the server asks one at a time).
const KEPT_ANSWERS: usize = 64;

fn inbox() -> std::sync::MutexGuard<'static, Inbox> {
    INBOX
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The order's look, if it is one; a preview's place must be a number.
pub(super) fn read(order: &romevi_session::Order) -> Option<Reading> {
    match order {
        romevi_session::Order::Look(look) => Some(Reading::Become(Wanted {
            token: look.token,
            model: look.model,
            pieces: look.pieces.clone(),
            variants: look.variants.clone(),
            height: look.height,
        })),
        romevi_session::Order::LookPreview(preview) => {
            let numbers = preview.position.iter().all(|value| value.is_finite())
                && preview.heading.is_finite();
            numbers.then(|| {
                Reading::Preview(Shown {
                    look: Wanted {
                        token: preview.token,
                        model: preview.model,
                        pieces: preview.pieces.clone(),
                        variants: preview.variants.clone(),
                        height: preview.height,
                    },
                    position: preview.position,
                    heading: preview.heading,
                })
            })
        }
        _ => None,
    }
}

/// A look order read.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Reading {
    Become(Wanted),
    Preview(Shown),
}

/// Keep `reading` in `inbox`: one of its kind that waited is answered as not made.
pub(super) fn keep(inbox: &mut Inbox, reading: Reading) {
    let replaced = match reading {
        Reading::Become(wanted) => inbox.become_look.replace(wanted),
        Reading::Preview(shown) => inbox.preview.replace(shown).map(|shown| shown.look),
    };
    if let Some(replaced) = replaced {
        tracing::info!(
            "look: order {} replaced by a newer one before it was carried out",
            replaced.token
        );
        answer_into(inbox, replaced.token, (false, Vec::new(), false));
    }
}

/// `answer`: whether it was made, the pieces missing, and whether its height could not be given.
fn answer_into(inbox: &mut Inbox, token: u32, answer: (bool, Vec<u32>, bool)) {
    let (made, missing, heightless) = answer;
    if inbox.answers.len() >= KEPT_ANSWERS {
        inbox.answers.remove(0);
    }
    inbox.answers.push(ToServer::LookMade {
        token,
        made,
        missing,
        heightless,
    });
}

/// From the session thread: the server's orders of one synchronisation.
pub(crate) fn orders(received: &[romevi_session::Order]) {
    let mut inbox = inbox();
    for reading in received.iter().filter_map(read) {
        keep(&mut inbox, reading);
    }
}

/// From the main thread: the newest look to become, taken.
pub(super) fn take_become() -> Option<Wanted> {
    inbox().become_look.take()
}

/// From the main thread: the newest preview, taken.
pub(super) fn take_preview() -> Option<Shown> {
    inbox().preview.take()
}

/// From the main thread: look order `token` was carried out (`made`), or not.
pub(super) fn answer(token: u32, made: bool, missing: Vec<u32>) {
    answer_into(&mut inbox(), token, (made, missing, false));
}

/// From the main thread: look order `token` was carried out, with the pieces `missing`; `heightless`
/// when this game could not give its height.
pub(super) fn answer_made(token: u32, missing: Vec<u32>, heightless: bool) {
    answer_into(&mut inbox(), token, (true, missing, heightless));
}

/// From the session thread: the answers to send.
pub(crate) fn requests() -> Vec<ToServer> {
    std::mem::take(&mut inbox().answers)
}

/// A seat taken back: what waited is dropped (the server forgot it too).
pub(crate) fn clear() {
    let mut inbox = inbox();
    inbox.become_look = None;
    inbox.preview = None;
    inbox.answers.clear();
}
