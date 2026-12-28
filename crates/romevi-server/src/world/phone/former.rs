// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a resource put in Contacts, Messages or News with their own functions
//! (`phone.Contacts.Add` and the like), as entries of the list that stands there once a resource
//! adds one with `AddEntry`: both kinds in one list, each with its own hooks.

use romevi_session::phone::CONTACTS;
use romevi_session::phone::Target;

use super::entries::{Entry, EntrySpec, Line, OptionSpec};
use super::{Part, PartFired, Phone};

/// The first number of such an entry: its place in its part is added. The server's own numbers
/// count up from 1 and stay below.
pub(super) const FIRST: u32 = 0x8000_0000;

fn part_of(word: &str) -> Option<Part> {
    match word {
        CONTACTS => Some(Part::Contacts),
        "messages" => Some(Part::Messages),
        "news" => Some(Part::News),
        _ => None,
    }
}

/// The title a resource gave the part that stands in for `word`, when it holds something.
pub(super) fn title(phone: &Phone, word: &str) -> Option<String> {
    let part = part_of(word).filter(|part| phone.active(*part))?;
    Some(match part {
        Part::Contacts => phone.contacts.label(),
        Part::Messages => phone.messages.label(),
        Part::News => phone.news.label(),
        Part::Gallery => return None,
    })
}

/// What the part that stands in for `word` holds.
pub(super) fn entries(phone: &Phone, word: &str) -> Vec<Entry> {
    let option = |label: &String| OptionSpec {
        label: label.clone(),
        ..OptionSpec::default()
    };
    let specs: Vec<EntrySpec> = match part_of(word) {
        Some(Part::Contacts) => phone
            .contacts
            .list
            .iter()
            .map(|contact| EntrySpec {
                label: contact.name.clone(),
                options: contact.actions.iter().map(|a| option(&a.label)).collect(),
                ..EntrySpec::default()
            })
            .collect(),
        Some(Part::Messages) => phone
            .messages
            .threads
            .iter()
            .map(|chat| EntrySpec {
                label: chat.title.clone(),
                dot: chat.unread > 0,
                options: chat.replies.iter().map(option).collect(),
                messages: chat
                    .messages
                    .iter()
                    .map(|message| Line {
                        mine: message.me,
                        text: message.text.clone(),
                        note: String::new(),
                    })
                    .collect(),
                ..EntrySpec::default()
            })
            .collect(),
        Some(Part::News) => phone
            .news
            .articles
            .iter()
            .map(|article| EntrySpec {
                label: article.headline.clone(),
                text: article.byline.clone(),
                body: article.text.clone(),
                ..EntrySpec::default()
            })
            .collect(),
        _ => Vec::new(),
    };
    specs
        .into_iter()
        .zip(FIRST..)
        .map(|(spec, token)| Entry {
            token,
            resource: String::new(),
            app: Target::Stock(word.to_owned()),
            spec,
            allowed: true,
            options_allowed: Vec::new(),
        })
        .collect()
}

/// `player` chose the entry `token` of `word`'s part, or with `option` that option of it: what
/// resources hear.
pub(super) fn picked(
    phone: &mut Phone,
    player: u64,
    word: &str,
    token: u32,
    option: Option<usize>,
) -> Option<PartFired> {
    let at = usize::try_from(token.checked_sub(FIRST)?).ok()?;
    match (part_of(word)?, option) {
        (Part::Contacts, None) => {
            let contact = phone.contacts.list.get(at)?.id.clone();
            Some(PartFired::ContactSelected { player, contact })
        }
        (Part::Contacts, Some(option)) => {
            let contact = phone.contacts.list.get(at)?;
            Some(PartFired::ContactAction {
                player,
                contact: contact.id.clone(),
                action: contact.actions.get(option)?.id.clone(),
            })
        }
        (Part::Messages, None) => {
            let chat = phone.messages.threads.get_mut(at)?;
            chat.unread = 0;
            Some(PartFired::ThreadOpened {
                player,
                chat: chat.id.clone(),
            })
        }
        (Part::Messages, Some(option)) => {
            let chat = phone.messages.threads.get(at)?;
            Some(PartFired::Reply {
                player,
                chat: chat.id.clone(),
                index: u32::try_from(option).ok()?,
                text: chat.replies.get(option)?.clone(),
            })
        }
        (Part::News, None) => {
            let article = phone.news.articles.get(at)?.id.clone();
            Some(PartFired::Article { player, article })
        }
        _ => None,
    }
}
