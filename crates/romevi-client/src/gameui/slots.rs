// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Which option stands on which button. An option keeps its button while it is shown, whatever
//! comes and goes beside it. More options than buttons go in pages: the last button turns them.

/// Which option: the interaction's id, and the option's key when it has several.
pub(crate) type Of = (u32, Option<u32>);

/// What a button is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Use {
    Option(Of),
    /// The next page.
    More,
}

/// What a button was for, and the words it had.
pub(crate) type Had<'a> = Option<(Use, &'a str)>;

/// Whether the option a button had, with its words, is this offer.
type Same<'a> = &'a dyn Fn(Of, &str, (Of, &str)) -> bool;

/// What each of `count` buttons is for now: `offers` are the options in order, with their words,
/// `before` what the buttons were for, `page` the page shown (from 0; past the last, the first).
pub(crate) fn arrange(
    count: usize,
    before: &[Had<'_>],
    offers: &[(Of, &str)],
    page: &mut usize,
) -> Vec<Option<Use>> {
    let paged = offers.len() > count;
    // The last button turns the page.
    let each = if paged {
        count.saturating_sub(1)
    } else {
        count
    }
    .max(1);
    if *page * each >= offers.len() {
        *page = 0;
    }
    let mut left: Vec<(Of, &str)> = offers
        .iter()
        .skip(*page * each)
        .take(each)
        .copied()
        .collect();
    let mut buttons: Vec<Option<Use>> = vec![None; count];
    let mut keep = |buttons: &mut Vec<Option<Use>>, same: Same<'_>| {
        for (button, had) in buttons.iter_mut().zip(before).take(each) {
            let Some((Use::Option(of), words)) = *had else {
                continue;
            };
            if button.is_none()
                && let Some(at) = left.iter().position(|offer| same(of, words, *offer))
            {
                *button = Some(Use::Option(left.remove(at).0));
            }
        }
    };
    keep(&mut buttons, &|of, _, offer| offer.0 == of);
    // The server numbers an interaction anew when it goes from one option to several.
    let gone = |of: Of| offers.iter().all(|offer| offer.0 != of);
    keep(&mut buttons, &|of, words, offer| {
        gone(of) && offer.1 == words
    });
    let mut left = left.into_iter();
    for button in buttons.iter_mut().take(each) {
        if button.is_none() {
            *button = left.next().map(|(of, _)| Use::Option(of));
        }
    }
    if paged && let Some(last) = buttons.last_mut() {
        *last = Some(Use::More);
    }
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: [&str; 7] = ["a", "b", "c", "d", "e", "f", "g"];

    fn offers(keys: &[u32]) -> Vec<(Of, &'static str)> {
        keys.iter()
            .map(|key| ((1, Some(*key)), WORDS[*key as usize]))
            .collect()
    }

    fn had(buttons: &[Option<Use>]) -> Vec<Had<'static>> {
        let words = |button: Use| match button {
            Use::Option((_, key)) => WORDS[key.unwrap_or(0) as usize],
            Use::More => "More",
        };
        buttons
            .iter()
            .map(|button| button.map(|button| (button, words(button))))
            .collect()
    }

    /// The keys on the buttons: `-` for none, `+` for the one that turns the page.
    fn keys(buttons: &[Option<Use>]) -> String {
        buttons
            .iter()
            .map(|button| match button {
                None => "-".to_owned(),
                Some(Use::More) => "+".to_owned(),
                Some(Use::Option((_, key))) => key.unwrap_or(0).to_string(),
            })
            .collect()
    }

    #[test]
    fn an_option_keeps_its_button_while_others_come_and_go() {
        let mut page = 0;
        let first = arrange(4, &[], &offers(&[1, 2, 3]), &mut page);
        assert_eq!(keys(&first), "123-");
        let less = arrange(4, &had(&first), &offers(&[2, 3]), &mut page);
        assert_eq!(keys(&less), "-23-");
        let more = arrange(4, &had(&less), &offers(&[2, 3, 4, 5]), &mut page);
        assert_eq!(keys(&more), "4235");
    }

    #[test]
    fn more_options_than_buttons_go_in_pages_that_come_round() {
        let (mut page, all) = (0, offers(&[1, 2, 3, 4, 5, 6]));
        let first = arrange(4, &[], &all, &mut page);
        assert_eq!(keys(&first), "123+");
        page += 1;
        let second = arrange(4, &had(&first), &all, &mut page);
        assert_eq!(keys(&second), "456+");
        page += 1;
        assert_eq!(keys(&arrange(4, &had(&second), &all, &mut page)), "123+");
        assert_eq!(page, 0);
        // Three buttons: two and the one that turns the page.
        page = 2;
        assert_eq!(keys(&arrange(3, &[], &all, &mut page)), "56+");
    }

    #[test]
    fn exactly_as_many_as_buttons_need_no_page() {
        let mut page = 1;
        let all = offers(&[1, 2, 3, 4]);
        assert_eq!(keys(&arrange(4, &[], &all, &mut page)), "1234");
        assert_eq!(page, 0);
        assert_eq!(keys(&arrange(4, &[], &[], &mut page)), "----");
    }

    #[test]
    fn one_option_that_becomes_several_stays_where_it_was() {
        let mut page = 0;
        let before = [
            Some((Use::Option((8, None)), "x")),
            Some((Use::Option((7, None)), "b")),
        ];
        let now = arrange(3, &before, &offers(&[1, 2]), &mut page);
        assert_eq!(keys(&now), "21-");
        let now = arrange(3, &before, &offers(&[2, 3]), &mut page);
        assert_eq!(keys(&now), "23-");
    }
}
