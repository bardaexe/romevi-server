// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server sends a game to put in its player's phone: the setup and the pictures.

use serde::{Deserialize, Serialize};

use super::{
    MAX_ALBUMS, MAX_APPS, MAX_LABEL, MAX_LIST, MAX_PHOTOS, MAX_PICTURE_BYTES, MAX_ROWS, MAX_TEXT,
    MIN_ROWS, STOCK_APPS, is_picture_name, is_stock, optional_ok, text_ok,
};
use crate::Error;

/// What an app's tile shows as its icon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Icon {
    /// A stock app's icon, by its word.
    Stock(String),
    /// A picture the server sent ([`Picture`]), by its name.
    Picture(String),
}

/// The borrowed Settings screen as an app fills it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rows {
    /// The header's big line and its second line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    /// [`MIN_ROWS`] to [`MAX_ROWS`] rows: the screen's two rows, then the row of its section.
    #[serde(default)]
    pub rows: Vec<String>,
    /// The section's title, shown with its row.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// The rows of the list page the second row opens; none: it is a row like the others.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub list: Vec<String>,
}

/// An album of a borrowed Gallery: its title, its cover (its first photo if none) and its
/// photos, by the pictures' names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Album {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    pub photos: Vec<String>,
}

/// The stock screen an app opens, filled with the resource's words and pictures; none: opening
/// it opens nothing in the game, and the resource hears it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    #[default]
    None,
    Settings(Rows),
    Gallery(Vec<Album>),
}

/// An app of a resource in one player's phone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct App {
    /// The server's id: what the game's reports name.
    pub id: u32,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<Icon>,
    #[serde(default)]
    pub screen: Screen,
    /// The dot on the tile.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub badge: bool,
}

/// Everything one player's phone shows of the resources: the order `phone`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub apps: Vec<App>,
    /// Stock apps without a tile, by word.
    pub hidden: Vec<String>,
    /// Stock apps whose opening opens nothing in the game; the resources hear it. [`CONTACTS`] is
    /// hidden by the game unless it is here or in `hidden`.
    pub taken: Vec<String>,
    /// Stock tiles with the dot of something new.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub badges: Vec<String>,
    /// Stock tiles greyed out: opening one opens nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled: Vec<String>,
}

/// A picture for the phone: a PNG of at most [`MAX_PICTURE_SIDE`] pixels a side, as base64. The
/// order `phonePicture`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub name: String,
    pub png: String,
}

impl Rows {
    fn checked(&self) -> bool {
        (MIN_ROWS..=MAX_ROWS).contains(&self.rows.len())
            && self.rows.iter().all(|row| text_ok(row, MAX_TEXT))
            && optional_ok(&self.title, MAX_TEXT)
            && optional_ok(&self.subtitle, MAX_TEXT)
            && optional_ok(&self.section, MAX_TEXT)
            && self.list.len() <= MAX_LIST
            && self.list.iter().all(|row| text_ok(row, MAX_TEXT))
    }
}

impl Album {
    fn checked(&self) -> bool {
        text_ok(&self.title, MAX_TEXT)
            && self.cover.as_deref().is_none_or(is_picture_name)
            && self.photos.len() <= MAX_PHOTOS
            && self.photos.iter().all(|photo| is_picture_name(photo))
    }
}

impl App {
    fn checked(&self) -> bool {
        let icon = match &self.icon {
            None => true,
            Some(Icon::Stock(word)) => is_stock(word),
            Some(Icon::Picture(name)) => is_picture_name(name),
        };
        let screen = match &self.screen {
            Screen::None => true,
            Screen::Settings(rows) => rows.checked(),
            Screen::Gallery(albums) => {
                albums.len() <= MAX_ALBUMS && albums.iter().all(Album::checked)
            }
        };
        self.id != 0 && text_ok(&self.label, MAX_LABEL) && icon && screen
    }
}

impl Setup {
    /// The setup, when it is one a game takes: at most [`MAX_APPS`] apps of distinct ids, each
    /// within its limits, and stock apps by known words.
    pub fn checked(self) -> Result<Self, Error> {
        let mut ids: Vec<u32> = self.apps.iter().map(|app| app.id).collect();
        ids.sort_unstable();
        ids.dedup();
        let words =
            |list: &[String]| list.len() <= STOCK_APPS.len() && list.iter().all(|w| is_stock(w));
        if self.apps.len() > MAX_APPS
            || ids.len() != self.apps.len()
            || !self.apps.iter().all(App::checked)
            || !words(&self.hidden)
            || !words(&self.taken)
            || !words(&self.badges)
            || !words(&self.disabled)
        {
            return Err(Error::BadFrame);
        }
        Ok(self)
    }

    /// The names of the pictures it shows.
    pub fn pictures(&self) -> Vec<&str> {
        let mut names = Vec::new();
        for app in &self.apps {
            if let Some(Icon::Picture(name)) = &app.icon {
                names.push(name.as_str());
            }
            if let Screen::Gallery(albums) = &app.screen {
                for album in albums {
                    names.extend(album.cover.as_deref());
                    names.extend(album.photos.iter().map(String::as_str));
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }
}

impl Picture {
    /// The picture, when it is one a game takes: a known name and at most
    /// [`MAX_PICTURE_BYTES`] of data (the PNG itself is read by the game).
    pub fn checked(self) -> Result<Self, Error> {
        // Base64 takes four characters for three bytes.
        let most = MAX_PICTURE_BYTES.div_ceil(3) * 4;
        if !is_picture_name(&self.name) || self.png.is_empty() || self.png.len() > most {
            return Err(Error::BadFrame);
        }
        Ok(self)
    }
}
