// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources are to hear of the parts the server fills in place of stock apps: contacts,
//! calls, messages, news and the gallery. Indexes count from 0 here and from 1 in scripts; every
//! hook names the player first.

use serde_json::{Value, json};

/// What a player did in a part of the server's, or what ended their call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PartFired {
    ContactSelected {
        player: u64,
        contact: String,
    },
    ContactAction {
        player: u64,
        contact: String,
        action: String,
    },
    CallAnswered {
        player: u64,
        call: u32,
    },
    CallEnded {
        player: u64,
        call: u32,
        by: &'static str,
    },
    ThreadOpened {
        player: u64,
        chat: String,
    },
    Reply {
        player: u64,
        chat: String,
        index: u32,
        text: String,
    },
    Article {
        player: u64,
        article: String,
    },
    GalleryPicture {
        player: u64,
        album: String,
        index: u32,
    },
}

impl PartFired {
    /// The hook's id and its arguments.
    pub(crate) fn hook(&self) -> (&'static str, Vec<Value>) {
        let one = |n: &u32| json!(n + 1);
        match self {
            PartFired::ContactSelected { player, contact } => (
                "Phone.OnContactSelected",
                vec![json!(player), json!(contact)],
            ),
            PartFired::ContactAction {
                player,
                contact,
                action,
            } => (
                "Phone.OnContactAction",
                vec![json!(player), json!(contact), json!(action)],
            ),
            PartFired::CallAnswered { player, call } => {
                ("Phone.OnCallAnswered", vec![json!(player), json!(call)])
            }
            PartFired::CallEnded { player, call, by } => (
                "Phone.OnCallEnded",
                vec![json!(player), json!(call), json!(by)],
            ),
            PartFired::ThreadOpened { player, chat } => {
                ("Phone.OnThreadOpened", vec![json!(player), json!(chat)])
            }
            PartFired::Reply {
                player,
                chat,
                index,
                text,
            } => (
                "Phone.OnMessageReply",
                vec![json!(player), json!(chat), one(index), json!(text)],
            ),
            PartFired::Article { player, article } => {
                ("Phone.OnNewsOpened", vec![json!(player), json!(article)])
            }
            PartFired::GalleryPicture {
                player,
                album,
                index,
            } => (
                "Phone.OnGalleryPictureSelected",
                vec![json!(player), json!(album), one(index)],
            ),
        }
    }
}
