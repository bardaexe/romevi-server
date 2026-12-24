// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's own overlay while its page is not there yet, as the framework draws it: the page's
//! own place, bar and friends column from the first frame, so that the page fades in over it
//! without a jump, with a calm sign that it is on its way, or why it did not open and two buttons.
//!
//! What to draw comes from `crate::pages::social::opening`; `crate::pages::compose` draws it. Here is
//! where everything goes ([`layout`], [`draw`]), and its words ([`words`]), which are painted into one
//! small picture ([`paint`]) again only when a word or the frame's size changes. The rest is a
//! handful of plain shapes ([`shape`]) a frame.

mod draw;
mod layout;
mod marks;
mod paint;
mod shape;
mod text;
mod words;

pub(crate) use draw::lay_out;
pub(crate) use layout::{Look, PAGE, PANEL_RADIUS, Scale, buttons};
pub(crate) use paint::{Sheet, SheetKey};
pub(crate) use shape::{Shape, WHITE, rounded};
pub(crate) use words::set_words;
