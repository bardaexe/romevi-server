// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The functions a manifest calls (`script`, `files`, `ui_page`, `dui_pages`, ...), installed in
//! its sandbox.

use super::*;
use mlua::{Lua, Value};
use romevi_session::{gfx, nui, permission};
use std::sync::Arc;

/// The key functions, and an error for every other name the manifest reads.
pub(super) fn install(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    install_lists(lua, reading)?;
    install_texts(lua, reading)?;
    install_compatible_mode(lua, reading)?;
    install_page(lua, reading)?;
    install_dui_pages(lua, reading)?;
    install_gfx_movies(lua, reading)?;
    install_sites(lua, reading)?;
    install_permissions(lua, reading)?;
    super::streamed::install_data_files(lua, reading)?;
    refuse_unknown(lua, reading)
}

/// The list keys (`scripts`, `files`, ... and their singulars): each entry checked and kept.
fn install_lists(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for (plural, singular) in LISTS {
        for name in [plural, singular] {
            key(lua, reading, name, move |reading, at, value| {
                let entries = match names(plural, singular, value)? {
                    Ok(entries) => entries,
                    Err(why) => return Ok(Err(why)),
                };
                for entry in entries {
                    if plural == "files" {
                        // Every entry may be a page's file; only some are the scripts' data.
                        if let Err(why) = check_page_file(&entry) {
                            return Ok(Err(why));
                        }
                        reading.ui_files.push(entry.clone());
                        if let Err(why) = check(plural, &entry) {
                            reading
                                .page_only
                                .get_or_insert_with(|| ManifestError::new(at, why));
                            continue;
                        }
                    } else if let Err(why) = check(plural, &entry) {
                        return Ok(Err(why));
                    }
                    reading.lists.entry(plural).or_default().push(entry);
                }
                Ok(Ok(()))
            })?;
        }
    }
    Ok(())
}

/// The text keys (`description`, `author`, `version`).
fn install_texts(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for name in TEXTS {
        key(lua, reading, name, move |reading, _, value| {
            let Value::String(text) = value else {
                return Ok(Err(format!(
                    "`{name}` takes quoted text ('...'), not {}",
                    kind(value)
                )));
            };
            let text = text.to_string_lossy();
            if text.chars().count() > TEXT || text.chars().any(char::is_control) {
                return Ok(Err(format!(
                    "`{name}` is one line of at most {TEXT} characters"
                )));
            }
            reading.texts.insert(name, text);
            Ok(Ok(()))
        })?;
    }
    Ok(())
}

/// `compatible_mode 'on'` or `'off'`: whether Pluto's new keywords are plain names in every
/// script of the resource.
fn install_compatible_mode(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    key(lua, reading, COMPATIBLE_MODE, |reading, _, value| {
        let words = format!("`{COMPATIBLE_MODE}` is '{ON}' or '{OFF}'");
        let Value::String(text) = value else {
            return Ok(Err(format!("{words}, not {}", kind(value))));
        };
        let on = match text.to_string_lossy().as_str() {
            ON => true,
            OFF => false,
            other => return Ok(Err(format!("{words}, not '{other}'"))),
        };
        if reading.compatible.is_some() {
            return Ok(Err(format!("`{COMPATIBLE_MODE}` is set twice")));
        }
        reading.compatible = Some(on);
        Ok(Ok(()))
    })
}

/// `ui_page`: the resource's page.
fn install_page(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    key(lua, reading, "ui_page", |reading, at, value| {
        let Value::String(path) = value else {
            return Ok(Err(format!(
                "`ui_page` takes a quoted file name ('ui/index.html'), not {}",
                kind(value)
            )));
        };
        let path = path.to_string_lossy();
        if path.contains("://") {
            return Ok(Err(format!(
                "`ui_page` is `{path}`: a page on the web cannot be a resource's page; ship the \
                 page's files with the resource"
            )));
        }
        if reading.page.is_some() {
            return Ok(Err(
                "`ui_page` is set twice; a resource has one page".to_owned()
            ));
        }
        if let Err(why) = nui::check_path(&path) {
            return Ok(Err(format!("in `ui_page`, {why}")));
        }
        reading.page = Some((path, at));
        Ok(Ok(()))
    })?;
    Ok(())
}

/// `gfx_movies` and `gfx_movie`: the game movies the resource may show over the game.
fn install_gfx_movies(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for name in ["gfx_movies", "gfx_movie"] {
        key(lua, reading, name, move |reading, _, value| {
            let movies = match names("gfx_movies", "gfx_movie", value)? {
                Ok(movies) => movies,
                Err(why) => return Ok(Err(why)),
            };
            for movie in movies {
                if let Err(why) = gfx::check_name(&movie) {
                    return Ok(Err(format!("in `{name}`, {why}")));
                }
                if !reading.gfx_movies.contains(&movie) {
                    reading.gfx_movies.push(movie);
                }
            }
            if reading.gfx_movies.len() > gfx::limits::MAX_LISTED {
                return Ok(Err(format!(
                    "a resource lists at most {} game movies",
                    gfx::limits::MAX_LISTED
                )));
            }
            Ok(Ok(()))
        })?;
    }
    Ok(())
}

/// `dui_pages` and `dui_page`: the pages the resource may draw into the world.
fn install_dui_pages(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for name in ["dui_pages", "dui_page"] {
        key(lua, reading, name, move |reading, _, value| {
            let pages = match names("dui_pages", "dui_page", value)? {
                Ok(pages) => pages,
                Err(why) => return Ok(Err(why)),
            };
            for page in pages {
                if page.contains("://") {
                    return Ok(Err(format!(
                        "`{name}` names `{page}`: a page on the web cannot be drawn into the \
                         world; ship the page's files with the resource"
                    )));
                }
                if let Err(why) = nui::check_path(&page) {
                    return Ok(Err(format!("in `{name}`, {why}")));
                }
                if !reading.dui_pages.contains(&page) {
                    reading.dui_pages.push(page);
                }
            }
            if reading.dui_pages.len() > nui::MAX_DUI_PAGES {
                return Ok(Err(format!(
                    "a resource draws at most {} pages into the world",
                    nui::MAX_DUI_PAGES
                )));
            }
            Ok(Ok(()))
        })?;
    }
    Ok(())
}

/// `ui_sites` and `ui_site`: the sites the page may reach.
fn install_sites(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    for name in ["ui_sites", "ui_site"] {
        key(lua, reading, name, move |reading, _, value| {
            let given = match value {
                Value::String(site) => vec![site.to_string_lossy()],
                Value::Table(table) => {
                    let mut sites = Vec::new();
                    for entry in sequence(table)? {
                        match entry {
                            Value::String(site) => sites.push(site.to_string_lossy()),
                            other => {
                                return Ok(Err(format!(
                                    "`{name}` lists sites in quotes, not {}",
                                    kind(&other)
                                )));
                            }
                        }
                    }
                    sites
                }
                other => {
                    return Ok(Err(format!(
                        "`{name}` takes sites in quotes ({{ 'https://cdn.example.com' }}), not {}",
                        kind(other)
                    )));
                }
            };
            let mut sites = Vec::with_capacity(given.len());
            for site in given {
                match nui::check_site(&site) {
                    Ok(site) => sites.push(site),
                    Err(why) => return Ok(Err(format!("in `{name}`, {why}"))),
                }
            }
            if reading.sites.len() + sites.len() > nui::MAX_SITES {
                return Ok(Err(format!(
                    "a page reaches at most {} sites",
                    nui::MAX_SITES
                )));
            }
            for site in sites {
                if !reading.sites.contains(&site) {
                    reading.sites.push(site);
                }
            }
            Ok(Ok(()))
        })?;
    }
    Ok(())
}

/// `permissions`: what the resource wants of players, each name with the reason they read.
fn install_permissions(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    key(lua, reading, "permissions", |reading, _, value| {
        let Value::Table(table) = value else {
            return Ok(Err(format!(
                "`permissions` takes a table ({{ email = 'We send your receipts there' }}), not {}",
                kind(value)
            )));
        };
        let mut given = Vec::new();
        for pair in table.pairs::<Value, Value>() {
            let (Value::String(name), reason) = pair? else {
                return Ok(Err(
                    "`permissions` gives each name its reason: { email = 'We send your receipts there' }"
                        .to_owned(),
                ));
            };
            let name = name.to_string_lossy();
            if !permission::NAMES.contains(&name.as_str()) {
                let names = permission::NAMES;
                return Ok(Err(match near(&name, names) {
                    Some(close) => {
                        format!("`permissions` has no `{name}` (did you mean `{close}`?)")
                    }
                    None => format!("`permissions` has no `{name}`; it has {}", names.join(", ")),
                }));
            }
            let reason = match &reason {
                Value::String(reason) => reason.to_string_lossy(),
                _ => String::new(),
            };
            let Some(reason) = permission::checked_reason(&reason) else {
                return Ok(Err(format!(
                    "in `permissions`, `{name}` needs its reason in quotes, for the players to read: \
                     one line of 1 to {} characters",
                    permission::MAX_REASON
                )));
            };
            given.push((name, reason.to_owned()));
        }
        given.sort();
        for (name, reason) in given {
            if reading.permissions.iter().any(|(known, _)| *known == name) {
                return Ok(Err(format!("`permissions` names `{name}` twice")));
            }
            reading.permissions.push((name, reason));
        }
        Ok(Ok(()))
    })
}

/// Every other name the manifest reads: an error that names it, and the closest key.
fn refuse_unknown(lua: &Lua, reading: &Shared) -> mlua::Result<()> {
    // Lua's own functions are globals already; any other name read is not a key.
    let shared = Arc::clone(reading);
    let unknown =
        lua.create_function(move |lua, (_, name): (Value, Value)| -> mlua::Result<()> {
            let at = line(lua);
            let message = match &name {
                Value::String(text) => {
                    let key = text.to_string_lossy();
                    gone(&key).unwrap_or_else(|| match near(&key, KEYS) {
                        Some(close) => format!("unknown key '{key}' (did you mean '{close}'?)"),
                        None => format!("unknown key '{key}'"),
                    })
                }
                other => format!("unknown key '{}'", kind(other)),
            };
            Err(refuse(&shared, at, message))
        })?;
    let meta = lua.create_table()?;
    meta.set("__index", unknown)?;
    lua.globals().set_metatable(Some(meta))
}
