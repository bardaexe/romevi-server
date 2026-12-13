//! The reference in `docs/api` is what the code makes: every Lua function, event, command,
//! setting and manifest key the code has is described and nothing described is gone (the
//! generator fails otherwise), every example compiles, and the committed files match.

#[test]
fn docs_api_is_what_the_code_makes() {
    let root = romevi_api::root();
    let files = romevi_api::generate(&root).unwrap_or_else(|error| panic!("{error:#}"));
    let differences = romevi_api::differences(&root, &files).unwrap();
    assert!(
        differences.is_empty(),
        "{}\nrun `cargo run -p romevi-api` and commit docs/api",
        differences.join("\n")
    );

    // Every id is one entry's, and of a kind the file lists.
    let api: serde_json::Value = serde_json::from_str(&files["romevi-api.json"]).unwrap();
    let schema: serde_json::Value = serde_json::from_str(romevi_api::SCHEMA).unwrap();
    assert_eq!(
        api["schema_version"],
        schema["properties"]["schema_version"]["const"]
    );
    let kinds = api["id_kinds"].as_object().unwrap();
    let mut ids = std::collections::BTreeSet::new();
    let lists = [
        &api["functions"],
        &api["classes"],
        &api["events"],
        &api["commands"],
        &api["settings"],
        &api["convars"],
        &api["manifest"],
        &api["aces"],
        &api["principals"],
        &api["natives"]["entries"],
    ];
    for entry in lists.iter().flat_map(|list| list.as_array().unwrap()) {
        let id = entry["id"].as_str().unwrap();
        let kind = id
            .strip_prefix("ref:")
            .and_then(|rest| rest.split_once('/'))
            .map(|(kind, _)| kind)
            .unwrap_or_else(|| panic!("`{id}` is not ref:<kind>/<name>"));
        assert!(kinds.contains_key(kind), "`{id}`: no id kind `{kind}`");
        assert!(ids.insert(id.to_owned()), "`{id}` names two entries");
    }
}
