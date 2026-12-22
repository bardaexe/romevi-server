// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a player's game asks of the server's resources on the control stream: which run
//! (`RESOURCES`). Their pages' files come on the files stream ([`crate::files`]).
//!
//! A server runs any number of resources, so a game reads them a page at a time: it asks
//! `RESOURCES <start>`, and each answer, `RESOURCES <total> <start> <list hash> <name>:<version>...`,
//! lists up to [`PER_ANSWER`] of them from `start` on. The list hash is the whole list's
//! ([`list_hash`]): a list that changed between two pages is read again ([`Gathered`]).
use super::*;
use crate::parse_field;

/// The most digits a `usize` has when written out (a total or a start).
const COUNT_DIGITS: usize = 20;
/// The longest head of a `RESOURCES` answer: `RESOURCES <total> <start> <list hash>`.
const ANSWER_HEAD: usize = "RESOURCES".len() + 2 * (1 + COUNT_DIGITS) + 1 + HASH_TEXT_LEN;
/// The longest resource in a `RESOURCES` answer: ` <name>:<version>`.
const ANSWER_ENTRY: usize = 1 + MAX_NAME + 1 + HASH_TEXT_LEN;
/// The most resources one `RESOURCES` answer lists: as many as fit one frame at their longest.
pub const PER_ANSWER: usize = (FRAME_LIMIT - ANSWER_HEAD) / ANSWER_ENTRY;
/// How many times a game reads the list again when it changed between two pages, before it
/// waits for its next look.
pub const GATHER_TRIES: usize = 3;

/// The request for the running resources from the `start`-th on.
pub fn request(start: usize) -> String {
    format!("RESOURCES {start}")
}

/// Where a `RESOURCES` request starts; a bare `RESOURCES` starts at the first.
pub fn parse_request(frame: &str) -> Result<usize, Error> {
    let mut fields = frame.split_whitespace();
    if fields.next() != Some("RESOURCES") {
        return Err(Error::BadFrame);
    }
    let start = match fields.next() {
        None => 0,
        some => parse_field(some)?,
    };
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    Ok(start)
}

/// The hash of a whole list of running resources, in its order: what every page of one
/// reading carries, so pages of two different lists are never put together.
pub fn list_hash(resources: &[ResourceInfo]) -> String {
    let mut hasher = blake3::Hasher::new();
    for resource in resources {
        hasher.update(resource.name.as_bytes());
        hasher.update(b":");
        hasher.update(resource.version_hash.as_bytes());
        hasher.update(b" ");
    }
    hasher.finalize().to_hex().to_string()
}

/// The answer to `RESOURCES <start>`: up to [`PER_ANSWER`] of `resources` from `start` on.
/// A start past the end lists none.
pub fn answer(resources: &[ResourceInfo], start: usize) -> String {
    let mut answer = format!(
        "RESOURCES {} {start} {}",
        resources.len(),
        list_hash(resources)
    );
    for resource in resources.iter().skip(start).take(PER_ANSWER) {
        answer.push(' ');
        answer.push_str(&resource.name);
        answer.push(':');
        answer.push_str(&resource.version_hash);
    }
    answer
}

/// One page of a `RESOURCES` answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// How many resources run in all.
    pub total: usize,
    /// Where in the whole list this page starts.
    pub start: usize,
    /// The whole list's hash ([`list_hash`]).
    pub list_hash: String,
    /// This page's resources, in their order.
    pub resources: Vec<ResourceInfo>,
}

/// The page a `RESOURCES` answer lists, or the `ERROR` sent instead.
pub fn running(frame: &str) -> Result<Page, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        Some("RESOURCES") => {}
        _ => return Err(Error::BadFrame),
    }
    let total: usize = parse_field(fields.next())?;
    let start: usize = parse_field(fields.next())?;
    let list_hash = fields.next().ok_or(Error::BadFrame)?;
    validate_hash(list_hash)?;
    let words: Vec<&str> = fields.take(PER_ANSWER + 1).collect();
    let listed_to = start.checked_add(words.len()).ok_or(Error::BadFrame)?;
    if words.len() > PER_ANSWER || listed_to > total {
        return Err(Error::BadFrame);
    }
    let mut resources: Vec<ResourceInfo> = Vec::with_capacity(words.len());
    for word in words {
        let (name, version) = word.split_once(':').ok_or(Error::BadFrame)?;
        validate_name(name)?;
        validate_hash(version)?;
        if resources.iter().any(|resource| resource.name == name) {
            return Err(Error::BadFrame);
        }
        resources.push(ResourceInfo {
            name: name.to_owned(),
            version_hash: version.to_owned(),
        });
    }
    Ok(Page {
        total,
        start,
        list_hash: list_hash.to_owned(),
        resources,
    })
}

/// The pages of one reading of the running resources, put together in order.
#[derive(Debug, Default)]
pub struct Gathered {
    list_hash: Option<String>,
    resources: Vec<ResourceInfo>,
}

/// What a page added to a reading.
#[derive(Debug, PartialEq, Eq)]
pub enum Gathering {
    /// More pages to ask for: the next starts at [`Gathered::next`].
    More,
    /// The whole list, read.
    Done(Vec<ResourceInfo>),
    /// The list changed since the first page: read it again from the start.
    Changed,
}

impl Gathered {
    /// Where the next page to ask for starts.
    pub fn next(&self) -> usize {
        self.resources.len()
    }

    /// Add `page`, which must start where the reading stands and add something until the end.
    /// A page of another list (another hash) starts the reading over.
    pub fn take(&mut self, page: Page) -> Result<Gathering, Error> {
        if self
            .list_hash
            .as_ref()
            .is_some_and(|hash| *hash != page.list_hash)
        {
            *self = Self::default();
            return Ok(Gathering::Changed);
        }
        let short = self.resources.len() + page.resources.len() < page.total;
        if page.start != self.resources.len() || (short && page.resources.is_empty()) {
            return Err(Error::BadFrame);
        }
        for resource in page.resources {
            if self.resources.iter().any(|seen| seen.name == resource.name) {
                return Err(Error::BadFrame);
            }
            self.resources.push(resource);
        }
        if short {
            self.list_hash = Some(page.list_hash);
            return Ok(Gathering::More);
        }
        if list_hash(&self.resources) != page.list_hash {
            return Err(Error::BadFrame);
        }
        Ok(Gathering::Done(std::mem::take(&mut self.resources)))
    }
}

#[cfg(test)]
mod tests;
