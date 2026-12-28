// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Files` as resources use it: real resources started in the test host.

use crate::resources::tests::Fixture;

#[test]
fn a_resource_writes_reads_lists_and_deletes_its_files() {
    let fixture = Fixture::new();
    fixture.resource(
        "maps",
        "scripts = ['server.lua']",
        r#"
        assert(Files.Read('race/one.json') == nil)
        assert(Files.Exists('race/one.json') == false)
        Files.Write('race/one.json', '{"laps":3}')
        Files.Write('bytes.bin', '\0\255\7')
        assert(Files.Read('race/one.json') == '{"laps":3}')
        assert(Files.Read('bytes.bin') == '\0\255\7')
        assert(Files.Exists('race/one.json') == true)
        local list = Files.List()
        assert(#list == 2, #list)
        assert(list[1].name == 'bytes.bin' and list[1].size == 3)
        assert(list[2].name == 'race/one.json' and list[2].size == 10)
        assert(#Files.List('race') == 1)
        assert(Files.Delete('bytes.bin') == true)
        assert(Files.Delete('bytes.bin') == false)
        "#,
    );
    fixture.resource(
        "other",
        "scripts = ['server.lua']",
        "assert(Files.Read('race/one.json') == nil) assert(#Files.List() == 0)",
    );
    let host = fixture.host(&["maps", "other"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    // In the server's data folder, not the resource's own.
    let kept = fixture
        .0
        .join("files")
        .join("maps")
        .join("race")
        .join("one.json");
    assert_eq!(std::fs::read(kept).unwrap(), br#"{"laps":3}"#);
    assert!(!fixture.0.join("maps").join("race").exists());
}

#[test]
fn a_bad_name_or_a_limit_raises_and_says_why() {
    let fixture = Fixture::new();
    fixture.resource(
        "a",
        "scripts = ['server.lua']",
        r#"
        local function why(f, ...)
            local ok, message = pcall(f, ...)
            assert(not ok)
            return message
        end
        local message = why(Files.Write, '../escape.txt', 'x')
        assert(message:find('Files.Write: `../escape.txt` is not a file name', 1, true), message)
        message = why(Files.Read, 'C:/windows')
        assert(message:find('Files.Read:', 1, true), message)
        message = why(Files.Write, 'big.bin', string.rep('x', 4 * 1024 * 1024 + 1))
        assert(message:find('largest file', 1, true), message)
        message = why(Files.Write, 'a.txt', 5)
        assert(message:find('argument 2', 1, true), message)
        message = why(Files.List, 7)
        assert(message:find('argument 1', 1, true), message)
        "#,
    );
    let host = fixture.host(&["a"]);
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
    assert!(!fixture.0.join("escape.txt").exists());
    assert!(!fixture.0.join("files").join("escape.txt").exists());
}
