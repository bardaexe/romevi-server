// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Messages and News filled by the server, on the borrowed list screen (`parts`), and the
//! Gallery's albums of the server's pictures.

use std::collections::VecDeque;

use romevi_session::phone::{Album, MAX_ALBUMS, MAX_PHOTOS, MAX_TEXT, Rows};
use serde::Deserialize;

use super::parts::{BACK, MAX_ID, MORE, Picked, fit, named, page, picked, screen};
use super::reports::Fired;
use super::{INVALID, LIMIT, Refused};

pub(crate) const ALL_CHATS: &str = "All chats";
pub(crate) const REPLY: &str = "Reply";
pub(crate) const MESSAGES: &str = "Messages";
pub(crate) const CHOOSE: &str = "Choose";
pub(crate) const ALL_NEWS: &str = "All news";
pub(crate) const ME: &str = "Me";
/// The titles of Messages, News and the Gallery when a resource gives none.
pub(crate) const MESSAGES_TITLE: &str = "Messages";
pub(crate) const NEWS_TITLE: &str = "News";
pub(crate) const GALLERY_TITLE: &str = "Gallery";
/// The most threads, messages kept a thread, characters a message, replies a thread.
pub(crate) const MAX_THREADS: usize = 16;
pub(crate) const MAX_MESSAGES: usize = 32;
pub(crate) const MAX_MESSAGE: usize = 200;
pub(crate) const MAX_REPLIES: usize = 8;
/// The most articles.
pub(crate) const MAX_ARTICLES: usize = 32;

/// One message: from the player (`me`) or the other side.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(crate) struct Message {
    pub me: bool,
    pub text: String,
}

/// One thread, as a resource gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct Thread {
    pub id: String,
    pub title: String,
    pub unread: u32,
    #[serde(skip)]
    pub messages: VecDeque<Message>,
    #[serde(skip)]
    pub replies: Vec<String>,
}

pub(crate) fn message_ok(message: &Message) -> bool {
    named(&message.text, MAX_MESSAGE)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum MessagesView {
    #[default]
    Threads,
    Thread(usize),
    Replies(usize),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Messages {
    pub title: String,
    pub threads: Vec<Thread>,
    page: usize,
    view: MessagesView,
}

impl Messages {
    pub(crate) fn active(&self) -> bool {
        !self.threads.is_empty()
    }

    pub(crate) fn label(&self) -> String {
        if self.title.is_empty() {
            MESSAGES_TITLE.to_owned()
        } else {
            self.title.clone()
        }
    }

    pub(crate) fn unread(&self) -> bool {
        self.threads.iter().any(|t| t.unread > 0)
    }

    /// The threads now: those kept keep their messages and replies.
    pub(crate) fn set_threads(&mut self, threads: Vec<Thread>) -> Result<(), Refused> {
        if threads.len() > MAX_THREADS {
            return Err(LIMIT);
        }
        if !threads
            .iter()
            .all(|t| named(&t.id, MAX_ID) && named(&t.title, MAX_TEXT))
        {
            return Err(INVALID);
        }
        let old = std::mem::take(&mut self.threads);
        self.threads = threads
            .into_iter()
            .map(|mut chat| {
                if let Some(kept) = old.iter().find(|o| o.id == chat.id) {
                    chat.messages = kept.messages.clone();
                    chat.replies = kept.replies.clone();
                }
                chat
            })
            .collect();
        self.page = 0;
        self.view = MessagesView::Threads;
        Ok(())
    }

    pub(crate) fn chat(&mut self, id: &str) -> Result<&mut Thread, Refused> {
        self.threads.iter_mut().find(|t| t.id == id).ok_or(INVALID)
    }

    /// A message at the end of thread `id`; one from the other side counts as unread.
    pub(crate) fn push(&mut self, id: &str, message: Message) -> Result<(), Refused> {
        if !message_ok(&message) {
            return Err(INVALID);
        }
        let chat = self.chat(id)?;
        if !message.me {
            chat.unread = chat.unread.saturating_add(1);
        }
        chat.messages.push_back(message);
        while chat.messages.len() > MAX_MESSAGES {
            chat.messages.pop_front();
        }
        Ok(())
    }

    fn line(chat: &Thread, message: &Message) -> String {
        let who = if message.me { ME } else { chat.title.as_str() };
        fit(&format!("{who}: {}", message.text))
    }

    pub(crate) fn rows(&self) -> Rows {
        let open = |at: usize| self.threads.get(at);
        match self.view {
            MessagesView::Thread(at) if let Some(chat) = open(at) => {
                let last = chat
                    .messages
                    .back()
                    .map_or(String::new(), |m| Self::line(chat, m));
                let lines: Vec<String> = chat
                    .messages
                    .iter()
                    .rev()
                    .take(MAX_LIST_ROWS)
                    .rev()
                    .map(|m| Self::line(chat, m))
                    .collect();
                let first = if chat.replies.is_empty() { BACK } else { REPLY };
                let lines = if lines.is_empty() {
                    vec![fit(BACK)]
                } else {
                    lines
                };
                screen(&chat.title, &last, &[first, MESSAGES, BACK], lines)
            }
            MessagesView::Replies(at) if let Some(chat) = open(at) => {
                screen(&chat.title, REPLY, &[BACK, CHOOSE], chat.replies.clone())
            }
            _ => {
                let titles: Vec<String> = self
                    .threads
                    .iter()
                    .map(|t| {
                        if t.unread > 0 {
                            format!("{} ({})", t.title, t.unread)
                        } else {
                            t.title.clone()
                        }
                    })
                    .collect();
                let first = titles.first().cloned().unwrap_or_else(|| BACK.to_owned());
                screen(
                    &self.label(),
                    "",
                    &[&first, ALL_CHATS],
                    page(&titles, self.page).0,
                )
            }
        }
    }

    fn open_thread(&mut self, player: u64, at: usize) -> Vec<Fired> {
        let Some(chat) = self.threads.get_mut(at) else {
            return Vec::new();
        };
        chat.unread = 0;
        self.view = MessagesView::Thread(at);
        vec![Fired::Part(super::PartFired::ThreadOpened {
            player,
            chat: chat.id.clone(),
        })]
    }

    pub(crate) fn selected(&mut self, player: u64, row: u32, list: bool) -> Vec<Fired> {
        match self.view {
            MessagesView::Threads => match (list, row) {
                (false, 0) => self.open_thread(player, 0),
                (true, row) => match picked(self.threads.len(), self.page, row) {
                    Some(Picked::More) => {
                        self.page += 1;
                        Vec::new()
                    }
                    Some(Picked::Item(at)) => self.open_thread(player, at),
                    None => Vec::new(),
                },
                _ => Vec::new(),
            },
            MessagesView::Thread(at) => {
                let replies = self.threads.get(at).is_some_and(|t| !t.replies.is_empty());
                match (list, row) {
                    (false, 0) if replies => self.view = MessagesView::Replies(at),
                    (false, 0 | 2) => self.view = MessagesView::Threads,
                    _ => {}
                }
                Vec::new()
            }
            MessagesView::Replies(at) => match (list, row) {
                (false, 0) => {
                    self.view = MessagesView::Thread(at);
                    Vec::new()
                }
                (true, row) => {
                    let Some(chat) = self.threads.get(at) else {
                        return Vec::new();
                    };
                    let Some(text) = chat.replies.get(row as usize).cloned() else {
                        return Vec::new();
                    };
                    let fired = Fired::Part(super::PartFired::Reply {
                        player,
                        chat: chat.id.clone(),
                        index: row,
                        text,
                    });
                    self.view = MessagesView::Thread(at);
                    vec![fired]
                }
                _ => Vec::new(),
            },
        }
    }

    pub(crate) fn back(&mut self, closed: bool) {
        if closed {
            self.view = MessagesView::Threads;
            self.page = 0;
        }
    }
}

/// The rows a list page holds.
const MAX_LIST_ROWS: usize = romevi_session::phone::MAX_LIST;

/// One article, as a resource gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct Article {
    pub id: String,
    pub headline: String,
    pub byline: String,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct News {
    pub title: String,
    pub articles: Vec<Article>,
    page: usize,
    open: Option<usize>,
}

impl News {
    pub(crate) fn active(&self) -> bool {
        !self.articles.is_empty()
    }

    pub(crate) fn label(&self) -> String {
        if self.title.is_empty() {
            NEWS_TITLE.to_owned()
        } else {
            self.title.clone()
        }
    }

    pub(crate) fn set(&mut self, articles: Vec<Article>) -> Result<(), Refused> {
        if articles.len() > MAX_ARTICLES {
            return Err(LIMIT);
        }
        let ok = |a: &Article| {
            named(&a.id, MAX_ID)
                && named(&a.headline, MAX_TEXT)
                && a.byline.len() <= MAX_TEXT
                && a.text.len() <= MAX_MESSAGE
        };
        if !articles.iter().all(ok) {
            return Err(INVALID);
        }
        self.articles = articles;
        self.page = 0;
        self.open = None;
        Ok(())
    }

    pub(crate) fn rows(&self) -> Rows {
        if let Some(article) = self.open.and_then(|at| self.articles.get(at)) {
            let body = if article.text.is_empty() {
                &article.headline
            } else {
                &article.text
            };
            return screen(
                &article.headline,
                &article.byline,
                &[body, BACK],
                Vec::new(),
            );
        }
        let headlines: Vec<String> = self.articles.iter().map(|a| a.headline.clone()).collect();
        let first = headlines
            .first()
            .cloned()
            .unwrap_or_else(|| MORE.to_owned());
        screen(
            &self.label(),
            "",
            &[&first, ALL_NEWS],
            page(&headlines, self.page).0,
        )
    }

    pub(crate) fn selected(&mut self, player: u64, row: u32, list: bool) -> Vec<Fired> {
        if self.open.is_some() {
            if !list && row == 1 {
                self.open = None;
            }
            return Vec::new();
        }
        let chosen = match (list, row) {
            (false, 0) => Some(Picked::Item(0)),
            (true, row) => picked(self.articles.len(), self.page, row),
            _ => None,
        };
        match chosen {
            Some(Picked::More) => {
                self.page += 1;
                Vec::new()
            }
            Some(Picked::Item(at)) if at < self.articles.len() => {
                self.open = Some(at);
                vec![Fired::Part(super::PartFired::Article {
                    player,
                    article: self.articles[at].id.clone(),
                })]
            }
            _ => Vec::new(),
        }
    }

    pub(crate) fn back(&mut self, closed: bool) {
        if closed {
            self.open = None;
            self.page = 0;
        }
    }
}

/// One album of the server's Gallery: pictures by the names the resource gave them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub(crate) struct GalleryAlbum {
    pub id: String,
    pub title: String,
    pub pictures: Vec<String>,
}

/// The Gallery as a resource fills it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Gallery {
    pub title: String,
    pub albums: Vec<GalleryAlbum>,
}

impl Gallery {
    pub(crate) fn active(&self) -> bool {
        !self.albums.is_empty()
    }

    pub(crate) fn label(&self) -> String {
        if self.title.is_empty() {
            GALLERY_TITLE.to_owned()
        } else {
            self.title.clone()
        }
    }

    pub(crate) fn set(&mut self, albums: Vec<GalleryAlbum>) -> Result<(), Refused> {
        let ok = |a: &GalleryAlbum| {
            named(&a.id, MAX_ID) && named(&a.title, MAX_TEXT) && a.pictures.len() <= MAX_PHOTOS
        };
        if albums.len() > MAX_ALBUMS || !albums.iter().all(ok) {
            return Err(INVALID);
        }
        self.albums = albums;
        Ok(())
    }

    /// The albums as the game is sent them (`picture`: a picture's name for the game).
    pub(crate) fn albums(&self, picture: impl Fn(&str) -> Option<String>) -> Vec<Album> {
        self.albums
            .iter()
            .map(|album| Album {
                title: fit(&album.title),
                cover: None,
                photos: album.pictures.iter().filter_map(|p| picture(p)).collect(),
            })
            .collect()
    }

    /// The player chose photo `photo` of album `album` (from 0).
    pub(crate) fn photo(&self, player: u64, album: u32, photo: u32) -> Vec<Fired> {
        let Some(found) = self.albums.get(album as usize) else {
            return Vec::new();
        };
        if photo as usize >= found.pictures.len() {
            return Vec::new();
        }
        vec![Fired::Part(super::PartFired::GalleryPicture {
            player,
            album: found.id.clone(),
            index: photo,
        })]
    }
}
