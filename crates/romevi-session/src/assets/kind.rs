// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The kinds of asset files: which extensions are taken, where in a resource, what each is to
//! scripts, and whether this build of ROME VI gives it to the game yet.
//!
//! A kind is accepted, served and cached before it is *registered* with the game: registration
//! is switched on per kind only once its route is proven in the game. Until then a game keeps
//! the file and reports "not supported by this client yet". Nothing that runs code is ever on
//! the list (no scripts, no Scaleform movies, no programs).

use serde::{Deserialize, Serialize};

/// What an asset file is, to scripts (`Assets.List(kind)`) and to the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A texture dictionary (`.ztd`) or one texture (`.dds`).
    Texture,
    /// A drawable, a drawable dictionary or a fragment (`.zdr`, `.zdd`, `.zft`): props,
    /// vehicles, peds' parts.
    Model,
    /// Collision bounds (`.zbn`).
    Bounds,
    /// Archetype definitions (`.ztyp`): the names a model is spawned by.
    Archetypes,
    /// Map placements (`.zmap`).
    Map,
    /// A clip dictionary (`.zcd`).
    Animation,
    /// Streamed metadata (`.zmt`) kept in `stream/`.
    Metadata,
    /// A character kit (`.zkit`): clothing and ped parts.
    Kit,
    /// A data file a resource lists in `data_files`, standing in for one of the game's own
    /// (`as`): streamed metadata (`.zmt`) or text (`.meta`, `.xml`).
    Data,
}

impl Kind {
    /// The kind's word in scripts and the index.
    pub fn word(self) -> &'static str {
        match self {
            Kind::Texture => "texture",
            Kind::Model => "model",
            Kind::Bounds => "bounds",
            Kind::Archetypes => "archetypes",
            Kind::Map => "map",
            Kind::Animation => "animation",
            Kind::Metadata => "metadata",
            Kind::Kit => "kit",
            Kind::Data => "data",
        }
    }

    /// The kind a script names (`Assets.List('model')`).
    pub fn from_word(word: &str) -> Option<Self> {
        ALL_KINDS.into_iter().find(|kind| kind.word() == word)
    }
}

/// Every kind, in the order the reference lists them.
pub const ALL_KINDS: [Kind; 9] = [
    Kind::Texture,
    Kind::Model,
    Kind::Bounds,
    Kind::Archetypes,
    Kind::Map,
    Kind::Animation,
    Kind::Metadata,
    Kind::Kit,
    Kind::Data,
];

/// Where in a resource a file of an extension may be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the resource's `stream/` folder, picked up by itself.
    Stream,
    /// Listed in `data_files` with the game's name for it (`as`).
    DataFile,
    /// Either.
    Both,
}

/// How a file of an extension is laid out, which decides its header check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A game resource: the 16-byte RSC8 header, then its two sections
    /// ([`super::header::check_resource`]).
    Resource,
    /// UTF-8 XML text.
    Text,
    /// A DDS image: one texture ([`super::dds`]), read whole.
    Dds,
}

/// One allowed extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extension {
    /// Lowercase, without the dot.
    pub extension: &'static str,
    pub kind: Kind,
    pub place: Place,
    pub layout: Layout,
    /// Whether this build gives a file of this extension to the game by default. Only kinds
    /// whose route is shown to work on the supported game build are on; the rest are kept and
    /// reported as not supported yet (a developer may try one: the framework's
    /// `ROMEVI_ASSETS_TRY` switch, see the custom assets guide).
    pub registers: bool,
}

/// Every extension an asset may have. Anything else, and every kind of code, is refused.
///
/// `ztd`, `zdr` and `ztyp` are on: a replaced texture dictionary and a new prop (drawable plus
/// archetypes) are shown working on the supported build by two independent projects. Every other
/// kind needs its own proof in the game first (the custom assets plan's phases 3 to 10); `dds`
/// waits for the texture stores' in-game checks.
pub const EXTENSIONS: [Extension; 13] = [
    resource("ztd", Kind::Texture, true),
    resource("zdr", Kind::Model, true),
    resource("zdd", Kind::Model, false),
    resource("zft", Kind::Model, false),
    resource("zbn", Kind::Bounds, false),
    resource("ztyp", Kind::Archetypes, true),
    resource("zmap", Kind::Map, false),
    resource("zcd", Kind::Animation, false),
    Extension {
        extension: "zmt",
        kind: Kind::Metadata,
        place: Place::Both,
        layout: Layout::Resource,
        registers: false,
    },
    resource("zkit", Kind::Kit, false),
    Extension {
        extension: "dds",
        kind: Kind::Texture,
        place: Place::Stream,
        layout: Layout::Dds,
        registers: false,
    },
    text("meta"),
    text("xml"),
];

/// A game resource file that only `stream/` holds.
const fn resource(extension: &'static str, kind: Kind, registers: bool) -> Extension {
    Extension {
        extension,
        kind,
        place: Place::Stream,
        layout: Layout::Resource,
        registers,
    }
}

/// A text data file, only in `data_files`.
const fn text(extension: &'static str) -> Extension {
    Extension {
        extension,
        kind: Kind::Data,
        place: Place::DataFile,
        layout: Layout::Text,
        registers: false,
    }
}

/// The allowed extension of `name` (its part after the one dot, any case).
pub fn extension_of(name: &str) -> Option<&'static Extension> {
    let (_, extension) = name.rsplit_once('.')?;
    EXTENSIONS
        .iter()
        .find(|known| known.extension.eq_ignore_ascii_case(extension))
}

impl Extension {
    /// Whether a file of this extension may be in `stream/`.
    pub fn in_stream(&self) -> bool {
        matches!(self.place, Place::Stream | Place::Both)
    }

    /// Whether a file of this extension may be a data file.
    pub fn in_data_files(&self) -> bool {
        matches!(self.place, Place::DataFile | Place::Both)
    }
}
