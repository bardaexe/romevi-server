// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// `count` resources named `r0`, `r1`, ..., each with its own version.
fn resources(count: usize) -> Vec<ResourceInfo> {
    (0..count)
        .map(|index| ResourceInfo {
            name: format!("r{index}"),
            version_hash: hash(index.to_string().as_bytes()),
        })
        .collect()
}

/// Every page of `list` read in turn, as a game reads them: the whole list.
fn read_all(list: &[ResourceInfo]) -> Vec<ResourceInfo> {
    let mut gathered = Gathered::default();
    loop {
        let page = running(&answer(list, gathered.next())).unwrap();
        match gathered.take(page).unwrap() {
            Gathering::More => {}
            Gathering::Done(all) => return all,
            Gathering::Changed => panic!("the list did not change"),
        }
    }
}

#[test]
fn a_resources_answer_is_counted_and_checked() {
    let (a, b) = (hash(b"a"), hash(b"b"));
    let list = [
        ResourceInfo {
            name: "hud".into(),
            version_hash: a.clone(),
        },
        ResourceInfo {
            name: "chat".into(),
            version_hash: b.clone(),
        },
    ];
    let whole = list_hash(&list);
    let page = running(&answer(&list, 0)).unwrap();
    assert_eq!(
        page,
        Page {
            total: 2,
            start: 0,
            list_hash: whole.clone(),
            resources: list.to_vec(),
        }
    );
    assert!(running(&answer(&[], 0)).unwrap().resources.is_empty());
    let too_many: Vec<String> = (0..=PER_ANSWER).map(|i| format!("r{i}:{a}")).collect();
    for bad in [
        format!("RESOURCES 1 0 {whole} hud:{a} chat:{b}"),
        format!("RESOURCES 2 1 {whole} hud:{a} chat:{b}"),
        format!("RESOURCES 9999 0 {whole} {}", too_many.join(" ")),
        format!("RESOURCES 2 0 {whole} hud:{a} hud:{b}"),
        format!("RESOURCES 1 0 {whole} hud{a}"),
        format!("RESOURCES 1 0 {whole} Hud:{a}"),
        format!("RESOURCES 1 0 {whole} hud:{}", &a[..63]),
        format!("RESOURCES 1 0 {} hud:{a}", &whole[..63]),
        format!("RESOURCES 1 0 hud:{a}"),
        format!("RESOURCES 2 hud:{a} chat:{b}"),
        format!("RESOURCE 1 0 {whole} hud:{a}"),
        "RESOURCES".to_string(),
        "ERROR".to_string(),
    ] {
        assert!(matches!(running(&bad), Err(Error::BadFrame)), "{bad}");
    }
    assert!(matches!(running("ERROR resource"), Err(Error::Resource)));
}

#[test]
fn a_request_names_where_its_page_starts() {
    assert_eq!(parse_request(&request(0)).unwrap(), 0);
    assert_eq!(parse_request(&request(300)).unwrap(), 300);
    assert_eq!(parse_request("RESOURCES").unwrap(), 0);
    for bad in ["RESOURCES x", "RESOURCES 1 2", "RESOURCES -1", "UI 1"] {
        assert!(matches!(parse_request(bad), Err(Error::BadFrame)), "{bad}");
    }
}

/// A page of the most resources one answer lists, each at its longest name and the head at its
/// longest, fits one frame.
#[test]
fn a_full_page_at_its_longest_fits_one_frame() {
    let longest: Vec<ResourceInfo> = (0..PER_ANSWER)
        .map(|index| ResourceInfo {
            name: format!("{index:0>width$}", width = MAX_NAME),
            version_hash: hash(b"page"),
        })
        .collect();
    let listed: Vec<String> = longest
        .iter()
        .map(|resource| format!("{}:{}", resource.name, resource.version_hash))
        .collect();
    // The total and the start at their most digits.
    let page = format!(
        "RESOURCES {} {} {} {}",
        usize::MAX,
        usize::MAX - PER_ANSWER,
        list_hash(&longest),
        listed.join(" ")
    );
    assert_eq!(page.len(), ANSWER_HEAD + PER_ANSWER * ANSWER_ENTRY);
    assert!(page.len() <= FRAME_LIMIT, "{}", page.len());
    assert_eq!(running(&page).unwrap().resources.len(), PER_ANSWER);
}

/// No count of resources is too many: 300 (and the 65th and later past the old 64) are read
/// whole, page by page, in their order.
#[test]
fn hundreds_of_resources_are_read_page_by_page() {
    for count in [0, 1, PER_ANSWER, PER_ANSWER + 1, 64, 65, 300] {
        let list = resources(count);
        assert_eq!(read_all(&list), list, "{count}");
    }
    let list = resources(300);
    let page = running(&answer(&list, 64)).unwrap();
    assert_eq!(page.start, 64);
    assert_eq!(page.resources[0].name, "r64");
    assert!(running(&answer(&list, 300)).unwrap().resources.is_empty());
}

/// Pages of a list that changed between them are never put together: the reading starts over.
/// A page that skips or repeats, or adds nothing before the end, is refused.
#[test]
fn a_list_that_changes_while_it_is_read_is_read_again() {
    let before = resources(200);
    let mut after = before.clone();
    after.remove(3);
    let mut gathered = Gathered::default();
    let first = running(&answer(&before, 0)).unwrap();
    assert_eq!(gathered.take(first).unwrap(), Gathering::More);
    let second = running(&answer(&after, gathered.next())).unwrap();
    assert_eq!(gathered.take(second).unwrap(), Gathering::Changed);
    assert_eq!(gathered.next(), 0);

    let list = resources(200);
    let mut gathered = Gathered::default();
    gathered.take(running(&answer(&list, 0)).unwrap()).unwrap();
    let skipped = running(&answer(&list, PER_ANSWER + 1)).unwrap();
    assert!(matches!(gathered.take(skipped), Err(Error::BadFrame)));
    let mut gathered = Gathered::default();
    gathered.take(running(&answer(&list, 0)).unwrap()).unwrap();
    let repeated = running(&answer(&list, 0)).unwrap();
    assert!(matches!(gathered.take(repeated), Err(Error::BadFrame)));
    let empty = Page {
        total: 2,
        start: 0,
        list_hash: list_hash(&list),
        resources: Vec::new(),
    };
    assert!(matches!(
        Gathered::default().take(empty),
        Err(Error::BadFrame)
    ));
}
