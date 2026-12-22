// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The primitives of the phone's parts the server fills: Contacts and calls, Messages, News and
//! the Gallery (`player.Phone.Contacts` and the others).

use romevi_script::mlua::{self, Lua, LuaSerdeExt, Table, Value};

use super::{Context, done};
use crate::world::phone::{Article, Contact, GalleryAlbum, Message, Part, Thread};

/// A list from Lua: an empty table is an empty list.
fn list<T: serde::de::DeserializeOwned>(lua: &Lua, value: Value) -> mlua::Result<Vec<T>> {
    match &value {
        Value::Table(table) if table.is_empty() => Ok(Vec::new()),
        Value::Nil => Ok(Vec::new()),
        _ => romevi_script::from_lua(lua, value),
    }
}

/// `nil, why` or the value.
fn answer<T>(result: Result<T, &'static str>) -> (Option<T>, Option<&'static str>) {
    match result {
        Ok(value) => (Some(value), None),
        Err(why) => (None, Some(why)),
    }
}

fn part(word: &str) -> Option<Part> {
    match word {
        "contacts" => Some(Part::Contacts),
        "messages" => Some(Part::Messages),
        "news" => Some(Part::News),
        "gallery" => Some(Part::Gallery),
        _ => None,
    }
}

pub(super) fn primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "contacts",
        |lua, (player, title, contacts): (u64, Option<String>, Value), c| {
            let contacts: Vec<Contact> = list(lua, contacts)?;
            Ok(done(c.registry().set_contacts(
                player,
                &c.resource,
                title,
                contacts,
            )))
        },
    )?;
    context.add(lua, table, "contactList", |lua, player: u64, c| {
        lua.to_value(&c.registry().contacts_of(player))
    })?;
    context.add(
        lua,
        table,
        "clearPart",
        |_, (player, word): (u64, String), c| {
            let Some(part) = part(&word) else {
                return Ok((false, Some(crate::world::phone::INVALID)));
            };
            Ok(done(c.registry().clear_part(player, part)))
        },
    )?;
    context.add(
        lua,
        table,
        "startCall",
        |_, (player, name, status, ringing): (u64, String, String, bool), c| {
            Ok(answer(c.registry().start_call(
                player,
                &c.resource,
                name,
                status,
                ringing,
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "callStatus",
        |_, (player, id, status): (u64, u32, String), c| {
            Ok(c.registry().call_status(player, id, status))
        },
    )?;
    context.add(lua, table, "endCall", |_, (player, id): (u64, u32), c| {
        Ok(c.registry().end_call(player, id))
    })?;
    context.add(lua, table, "call", |_, player: u64, c| {
        Ok(c.registry()
            .call_of(player)
            .map_or((None, None), |(id, ringing)| (Some(id), Some(ringing))))
    })?;
    Ok(())
}

/// Messages.
pub(super) fn message_primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "threads",
        |lua, (player, title, threads): (u64, Option<String>, Value), c| {
            let threads: Vec<Thread> = list(lua, threads)?;
            Ok(done(c.registry().set_threads(
                player,
                &c.resource,
                title,
                threads,
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "thread",
        |lua, (player, id, messages, replies): (u64, String, Value, Value), c| {
            let messages: Option<Vec<Message>> = match messages {
                Value::Nil => None,
                other => Some(list(lua, other)?),
            };
            let replies: Option<Vec<String>> = match replies {
                Value::Nil => None,
                other => Some(list(lua, other)?),
            };
            Ok(done(c.registry().set_messages(
                player,
                &c.resource,
                &id,
                messages,
                replies,
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "push",
        |lua, (player, id, message): (u64, String, Value), c| {
            let message: Message = romevi_script::from_lua(lua, message)?;
            Ok(done(c.registry().push_message(
                player,
                &c.resource,
                &id,
                message,
            )))
        },
    )?;
    Ok(())
}

/// News and the Gallery.
pub(super) fn news_primitives(lua: &Lua, table: &Table, context: &Context) -> mlua::Result<()> {
    context.add(
        lua,
        table,
        "news",
        |lua, (player, title, articles): (u64, Option<String>, Value), c| {
            let articles: Vec<Article> = list(lua, articles)?;
            Ok(done(c.registry().set_news(
                player,
                &c.resource,
                title,
                articles,
            )))
        },
    )?;
    context.add(
        lua,
        table,
        "gallery",
        |lua, (player, title, albums): (u64, Option<String>, Value), c| {
            let albums: Vec<GalleryAlbum> = list(lua, albums)?;
            Ok(done(c.registry().set_gallery(
                player,
                &c.resource,
                title,
                albums,
            )))
        },
    )?;
    Ok(())
}
