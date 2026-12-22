// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The player's yes or no to a server's pages reaching sites on the web (`ui_sites`). A site
//! a page lists is reached only once the player allowed it for that server: until then, and
//! after a no, it is left out of the page's sites, so every request to it is refused
//! ([`crate::web`]).
//!
//! The answers are kept by the launcher, on the player's PC, per server and site; the game asks
//! them (`romevi-client` `site_consent.rs`) and asks the player about the sites not decided yet
//! with a prompt of the framework's own. Only the player's click on that prompt answers it: the
//! prompt carries an id of [`PROMPT_ID_BYTES`] random bytes, made in the game and never sent to
//! the server, and an answer naming any other id is not taken. What a server sends, or a page
//! shows, cannot name it.

use std::collections::{BTreeMap, BTreeSet};

/// The random bytes of a prompt's id, before it is written as hex.
pub const PROMPT_ID_BYTES: usize = 16;

/// What the player said about a site, for one server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allowed,
    Refused,
}

/// A prompt open now: its id and the sites it asks about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub id: String,
    pub sites: Vec<String>,
}

/// One server's answers, as the launcher last said, and the prompt open now.
#[derive(Debug, Default)]
pub struct Consent {
    answers: BTreeMap<String, Answer>,
    /// The answers given here that the launcher has not taken yet: they count before what it says.
    given: BTreeMap<String, Answer>,
    open: Option<Prompt>,
    /// Sites the player closed the prompt on without an answer, or whose answer the launcher did
    /// not keep: not reached, and not asked again this session.
    later: BTreeSet<String>,
}

impl Consent {
    /// Of `sites` (a page's), those the player allowed, in their order.
    pub fn allowed(&self, sites: &[String]) -> Vec<String> {
        sites
            .iter()
            .filter(|site| self.answers.get(*site) == Some(&Answer::Allowed))
            .cloned()
            .collect()
    }

    /// The launcher's answers now, for every site asked about: those it left out are not
    /// decided. Whether what is allowed changed.
    pub fn heard(&mut self, mut answers: BTreeMap<String, Answer>) -> bool {
        answers.extend(self.given.clone());
        let allowed = |answers: &BTreeMap<String, Answer>| -> BTreeSet<String> {
            answers
                .iter()
                .filter(|(_, answer)| **answer == Answer::Allowed)
                .map(|(site, _)| site.clone())
                .collect()
        };
        let changed = allowed(&self.answers) != allowed(&answers);
        self.answers = answers;
        changed
    }

    /// Of `listed` (every site the server's pages list), those to ask the player about now: not
    /// decided, not put off, and none while a prompt is open. With `id` (fresh random bytes as
    /// hex) the prompt is opened.
    pub fn ask(&mut self, listed: &BTreeSet<String>, id: String) -> Option<Prompt> {
        if self.open.is_some() {
            return None;
        }
        let sites: Vec<String> = listed
            .iter()
            .filter(|site| !self.answers.contains_key(*site) && !self.later.contains(*site))
            .cloned()
            .collect();
        if sites.is_empty() || id.len() != PROMPT_ID_BYTES * 2 {
            return None;
        }
        let prompt = Prompt { id, sites };
        self.open = Some(prompt.clone());
        Some(prompt)
    }

    /// The prompt open now, if any.
    pub fn open(&self) -> Option<&Prompt> {
        self.open.as_ref()
    }

    /// The player answered prompt `id`: the sites they allowed (every other one it asked about
    /// is refused), or `None` when they closed it without an answer. The answers to tell the
    /// launcher; none when `id` is not the prompt open (an answer the player did not give), or
    /// for a close.
    pub fn answer(
        &mut self,
        id: &str,
        allow: Option<&BTreeSet<String>>,
    ) -> Option<Vec<(String, Answer)>> {
        if self.open.as_ref().is_none_or(|prompt| prompt.id != id) {
            return None;
        }
        let prompt = self.open.take()?;
        let Some(allow) = allow else {
            self.later.extend(prompt.sites);
            return None;
        };
        let answers: Vec<(String, Answer)> = prompt
            .sites
            .into_iter()
            .map(|site| {
                let answer = if allow.contains(&site) {
                    Answer::Allowed
                } else {
                    Answer::Refused
                };
                (site, answer)
            })
            .collect();
        self.answers.extend(answers.iter().cloned());
        self.given.extend(answers.iter().cloned());
        Some(answers)
    }

    /// The launcher has the answer about `site`: from now on what it says counts.
    pub fn kept(&mut self, site: &str) {
        self.given.remove(site);
    }

    /// The launcher does not keep the answer about `site` (it keeps no more): the player could
    /// not take a yes back, so the site is not reached, and not asked about again this session.
    /// Whether it was allowed.
    pub fn not_kept(&mut self, site: &str) -> bool {
        self.given.remove(site);
        self.later.insert(site.to_owned());
        self.answers.remove(site) == Some(Answer::Allowed)
    }

    /// The prompt goes without an answer (the game left the server, or its sites are no longer
    /// listed): asked again later.
    pub fn close(&mut self) {
        self.open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "00112233445566778899aabbccddeeff";
    const OTHER: &str = "ffeeddccbbaa99887766554433221100";

    fn sites(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|site| (*site).to_owned()).collect()
    }

    fn answers(list: &[(&str, Answer)]) -> BTreeMap<String, Answer> {
        list.iter()
            .map(|(site, answer)| ((*site).to_owned(), *answer))
            .collect()
    }

    #[test]
    fn nothing_is_reached_before_the_player_allows_it() {
        let consent = Consent::default();
        let listed = vec!["https://cdn.example.com".to_owned()];
        assert!(consent.allowed(&listed).is_empty());
    }

    #[test]
    fn the_player_is_asked_about_undecided_sites_once_and_their_yes_counts() {
        let mut consent = Consent::default();
        consent.heard(answers(&[("https://a.example.com", Answer::Refused)]));
        let listed = sites(&["https://a.example.com", "https://b.example.com"]);
        let prompt = consent.ask(&listed, ID.into()).expect("asked");
        assert_eq!(prompt.sites, ["https://b.example.com"]);
        // One prompt at a time.
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
        assert_eq!(
            consent.answer(ID, Some(&sites(&["https://b.example.com"]))),
            Some(vec![("https://b.example.com".to_owned(), Answer::Allowed)])
        );
        let all: Vec<String> = listed.iter().cloned().collect();
        assert_eq!(consent.allowed(&all), ["https://b.example.com"]);
        // Decided: not asked again.
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
    }

    #[test]
    fn an_answer_to_another_prompt_is_not_taken() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com"]);
        consent.ask(&listed, ID.into()).expect("asked");
        assert_eq!(consent.answer(OTHER, Some(&listed)), None);
        assert_eq!(consent.answer("", Some(&listed)), None);
        assert!(
            consent
                .allowed(&["https://a.example.com".into()])
                .is_empty()
        );
        // The real prompt is still open.
        assert_eq!(consent.open().map(|prompt| prompt.id.as_str()), Some(ID));
    }

    #[test]
    fn a_prompt_needs_a_full_random_id() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com"]);
        assert_eq!(consent.ask(&listed, "1".into()), None);
        assert_eq!(consent.open(), None);
    }

    #[test]
    fn each_site_has_its_own_answer() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com", "https://b.example.com"]);
        consent.ask(&listed, ID.into()).expect("asked");
        // A site the prompt did not ask about is not decided by naming it.
        let allow = sites(&["https://a.example.com", "https://other.example.com"]);
        consent.answer(ID, Some(&allow)).expect("taken");
        let all: Vec<String> = listed.iter().chain(&allow).cloned().collect();
        assert_eq!(
            consent.allowed(&all),
            ["https://a.example.com", "https://a.example.com"]
        );
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
    }

    #[test]
    fn an_answer_counts_until_the_launcher_has_it() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com"]);
        let all: Vec<String> = listed.iter().cloned().collect();
        consent.ask(&listed, ID.into()).expect("asked");
        consent.answer(ID, Some(&listed)).expect("taken");
        // What the launcher said before it had the answer changes nothing, and asks nothing.
        assert!(!consent.heard(BTreeMap::new()));
        assert_eq!(consent.allowed(&all), all);
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
        // Once it has it, its word counts: forgotten there, the site is asked about again.
        consent.kept(&all[0]);
        assert!(consent.heard(BTreeMap::new()));
        assert!(consent.ask(&listed, OTHER.into()).is_some());
    }

    #[test]
    fn an_answer_the_launcher_does_not_keep_reaches_nothing_and_asks_no_more() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com"]);
        let all: Vec<String> = listed.iter().cloned().collect();
        consent.ask(&listed, ID.into()).expect("asked");
        consent.answer(ID, Some(&listed)).expect("taken");
        assert!(consent.not_kept(&all[0]));
        assert!(consent.allowed(&all).is_empty());
        consent.heard(BTreeMap::new());
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
    }

    #[test]
    fn a_close_puts_the_sites_off_for_the_session() {
        let mut consent = Consent::default();
        let listed = sites(&["https://a.example.com"]);
        consent.ask(&listed, ID.into()).expect("asked");
        assert_eq!(consent.answer(ID, None), None);
        assert_eq!(consent.ask(&listed, OTHER.into()), None);
    }

    #[test]
    fn a_yes_taken_back_in_the_launcher_stops_the_site_at_once() {
        let mut consent = Consent::default();
        let site = "https://a.example.com".to_owned();
        assert!(consent.heard(answers(&[(&site, Answer::Allowed)])));
        assert_eq!(
            consent.allowed(std::slice::from_ref(&site)),
            std::slice::from_ref(&site)
        );
        assert!(!consent.heard(answers(&[(&site, Answer::Allowed)])));
        // Taken back: no longer allowed, and asked again.
        assert!(consent.heard(BTreeMap::new()));
        assert!(consent.allowed(std::slice::from_ref(&site)).is_empty());
        assert!(consent.ask(&sites(&[&site]), ID.into()).is_some());
    }
}
