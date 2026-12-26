// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The name a script most likely meant, for errors that name a mistake (`Did you mean 'Name'?`).
//! Here and not in the API's Lua: comparing one name with the hundred of a class costs more
//! instructions than a script may run at a time.

/// A name longer than this, in bytes, is no mistyped one.
const LONGEST: usize = 64;
/// One edit is allowed for every this many bytes of the name, and one at least.
const BYTES_PER_EDIT: usize = 3;

/// The one of `names` closest to `name`: the same but for case, or a close spelling (the first of
/// those with the fewest edits); none when none is close.
pub(super) fn closest<'a>(name: &str, names: &'a [String]) -> Option<&'a str> {
    if name.len() > LONGEST {
        return None;
    }
    if let Some(same) = names.iter().find(|other| other.eq_ignore_ascii_case(name)) {
        return Some(same);
    }
    let most = (name.len() / BYTES_PER_EDIT).max(1);
    names
        .iter()
        .filter(|other| other.len().abs_diff(name.len()) <= most)
        .map(|other| (edits(name.as_bytes(), other.as_bytes()), other))
        .filter(|(edits, _)| *edits <= most)
        .min_by_key(|(edits, _)| *edits)
        .map(|(_, other)| other.as_str())
}

/// Edits from one name to the other: a letter added, removed or changed, or two swapped.
fn edits(a: &[u8], b: &[u8]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, letter) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, other) in b.iter().enumerate() {
            let mut best = (last[j + 1] + 1)
                .min(row[j] + 1)
                .min(last[j] + usize::from(letter != other));
            if i > 0 && j > 0 && *letter == b[j - 1] && a[i - 1] == *other {
                best = best.min(before[j - 1] + 1);
            }
            row.push(best);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn a_name_wrong_by_case_or_a_few_letters_is_found() {
        let list = names(&["Wait", "Name", "IsActive", "Deposit"]);
        for (mistyped, meant) in [
            ("name", "Name"),
            ("Wiat", "Wait"),
            ("isActive", "IsActive"),
            ("Depost", "Deposit"),
        ] {
            assert_eq!(closest(mistyped, &list), Some(meant), "{mistyped}");
        }
    }

    #[test]
    fn a_name_like_no_other_and_one_without_end_have_none() {
        let list = names(&["Wait", "Name"]);
        assert_eq!(closest("NoSuch", &list), None);
        assert_eq!(closest("", &list), None);
        assert_eq!(closest(&"Name".repeat(100_000), &list), None);
        assert_eq!(closest("Name", &[]), None);
    }
}
