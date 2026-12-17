// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What resources put in the parts the server fills in place of stock apps: the contacts, the
//! call, the message threads, the news and the gallery of one player's phone.

use romevi_session::phone::{MAX_APPS, MAX_TEXT};

use super::parts::{Call, Contact};
use super::stock::Part;
use super::stories::{Article, GalleryAlbum, Message, Thread};
use super::{INVALID, Phone, Refused, Registry};

impl Registry {
    /// `resource` fills (or empties) part `part` of `player`'s phone with `fill`. A part that
    /// shows nothing yet needs room for its tile.
    fn fill(
        &mut self,
        player: u64,
        resource: &str,
        part: Part,
        fill: impl FnOnce(&mut Phone) -> Result<(), Refused>,
    ) -> Result<(), Refused> {
        let fresh = self.fresh_id();
        let phone = self.phone(player)?;
        if !phone.active(part) && phone.apps.len() + phone.parts_shown() >= MAX_APPS {
            return Err(super::LIMIT);
        }
        fill(phone)?;
        phone.part_ids.entry(part).or_insert(fresh);
        phone.fillers.insert(part, resource.to_owned());
        if !phone.active(part) {
            phone.fillers.remove(&part);
        }
        Ok(())
    }

    pub(crate) fn set_contacts(
        &mut self,
        player: u64,
        resource: &str,
        title: Option<String>,
        list: Vec<Contact>,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::Contacts, |phone| {
            phone.contacts.set(list)?;
            if let Some(title) = title {
                phone.contacts.title = title;
            }
            Ok(())
        })
    }

    pub(crate) fn contacts_of(&self, player: u64) -> Vec<Contact> {
        self.phones
            .get(&player)
            .map_or_else(Vec::new, |p| p.contacts.list.clone())
    }

    /// A call on `player`'s phone (ringing: coming in): its id.
    pub(crate) fn start_call(
        &mut self,
        player: u64,
        resource: &str,
        name: String,
        status: String,
        ringing: bool,
    ) -> Result<u32, Refused> {
        let id = self.fresh_id();
        let ended = self
            .phones
            .get(&player)
            .and_then(|p| p.contacts.call.as_ref())
            .map(|c| c.id);
        self.fill(player, resource, Part::Contacts, |phone| {
            phone.contacts.call = Some(Call {
                id,
                name,
                status,
                ringing,
            });
            Ok(())
        })?;
        if let Some(call) = ended {
            self.fired
                .push(super::Fired::Part(super::PartFired::CallEnded {
                    player,
                    call,
                    by: "server",
                }));
        }
        Ok(id)
    }

    /// The call `id` on `player`'s phone says `status` now. False when it is not on.
    pub(crate) fn call_status(&mut self, player: u64, id: u32, status: String) -> bool {
        let Some(call) = self
            .phones
            .get_mut(&player)
            .and_then(|p| p.contacts.call.as_mut())
        else {
            return false;
        };
        if call.id != id {
            return false;
        }
        call.status = status;
        true
    }

    /// The server ends call `id` on `player`'s phone. False when it was not on.
    pub(crate) fn end_call(&mut self, player: u64, id: u32) -> bool {
        let Some(phone) = self.phones.get_mut(&player) else {
            return false;
        };
        if phone.contacts.call.as_ref().is_none_or(|c| c.id != id) {
            return false;
        }
        phone.contacts.call = None;
        self.fired
            .push(super::Fired::Part(super::PartFired::CallEnded {
                player,
                call: id,
                by: "server",
            }));
        true
    }

    /// The call on `player`'s phone, if any.
    pub(crate) fn call_of(&self, player: u64) -> Option<(u32, bool)> {
        let call = self.phones.get(&player)?.contacts.call.as_ref()?;
        Some((call.id, call.ringing))
    }

    pub(crate) fn set_threads(
        &mut self,
        player: u64,
        resource: &str,
        title: Option<String>,
        threads: Vec<Thread>,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::Messages, |phone| {
            phone.messages.set_threads(threads)?;
            if let Some(title) = title {
                phone.messages.title = title;
            }
            Ok(())
        })
    }

    pub(crate) fn set_messages(
        &mut self,
        player: u64,
        resource: &str,
        chat: &str,
        messages: Option<Vec<Message>>,
        replies: Option<Vec<String>>,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::Messages, |phone| {
            if messages.as_ref().is_some_and(|messages| {
                messages.len() > super::stories::MAX_MESSAGES
                    || !messages.iter().all(super::stories::message_ok)
            }) {
                return Err(INVALID);
            }
            if let Some(replies) = &replies
                && (replies.len() > super::stories::MAX_REPLIES
                    || !replies
                        .iter()
                        .all(|r| super::parts::named(r, MAX_TEXT)))
            {
                return Err(INVALID);
            }
            let found = phone.messages.chat(chat)?;
            if let Some(messages) = messages {
                found.messages = messages.into();
            }
            if let Some(replies) = replies {
                found.replies = replies;
            }
            Ok(())
        })
    }

    pub(crate) fn push_message(
        &mut self,
        player: u64,
        resource: &str,
        chat: &str,
        message: Message,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::Messages, |phone| {
            phone.messages.push(chat, message)
        })
    }

    pub(crate) fn set_news(
        &mut self,
        player: u64,
        resource: &str,
        title: Option<String>,
        articles: Vec<Article>,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::News, |phone| {
            phone.news.set(articles)?;
            if let Some(title) = title {
                phone.news.title = title;
            }
            Ok(())
        })
    }

    pub(crate) fn set_gallery(
        &mut self,
        player: u64,
        resource: &str,
        title: Option<String>,
        albums: Vec<GalleryAlbum>,
    ) -> Result<(), Refused> {
        self.fill(player, resource, Part::Gallery, |phone| {
            phone.gallery.set(albums)?;
            if let Some(title) = title {
                phone.gallery.title = title;
            }
            Ok(())
        })
    }

    /// Part `part` of `player`'s phone emptied: the stock app as the settings say again. A call
    /// stays when Contacts is emptied.
    pub(crate) fn clear_part(&mut self, player: u64, part: Part) -> Result<(), Refused> {
        let phone = self.phone(player)?;
        let call = phone.contacts.call.take();
        let filler = phone.fillers.get(&part).cloned();
        phone.clear(part);
        if part == Part::Contacts && call.is_some() {
            phone.contacts.call = call;
            if let Some(filler) = filler {
                phone.fillers.insert(part, filler);
            }
        } else if part != Part::Contacts {
            phone.contacts.call = call;
        }
        Ok(())
    }
}
