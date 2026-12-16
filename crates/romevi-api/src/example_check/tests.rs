// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

#[test]
fn lua_is_read_as_tokens() {
    let (tokens, comments) = lex("local a = 'x' .. [[y\nz]] -- note\nprint(a, 1.5e+3, ...)");
    let texts: Vec<&str> = tokens.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "local", "a", "=", "x", "..", "y\nz", "print", "(", "a", ",", "1.5e+3", ",", "...", ")"
        ]
    );
    assert_eq!(tokens[6].line, 3);
    assert_eq!(comments, [(2, " note".to_owned())]);
}

#[test]
fn calls_are_split_into_arguments() {
    let (tokens, _) = lex("f(a, g(b, c), function(x, y) local p, q = 1, 2 end, { 1, 2 })");
    let args = call_args(&tokens, 1).unwrap();
    assert_eq!(args.len(), 4);
    let (tokens, _) = lex("f()");
    assert!(call_args(&tokens, 1).unwrap().is_empty());
}

#[test]
fn names_rule_5_does_not_allow_are_found() {
    assert!(model_like("prop_bench_01") && model_like("s_m_y_cop_01"));
    assert!(!model_like("my_value") && !model_like("airbus_x"));
    assert_eq!(
        names_platform(concat!("Works like on Five", "M")),
        Some(concat!("five", "m"))
    );
    assert_eq!(names_platform("GTA VI natives"), None);
    assert_eq!(names_platform("innovation"), None);
    assert!(given_names("The weather's name (`'CLEAR'`, `'RAIN'`)").contains("RAIN"));
}
