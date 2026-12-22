// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A script's failure in words for its author: which file, which line, what went wrong.
use super::{allowed, lex};
use mlua::Error;

/// What starts an error that ends a waiting thread quietly (1.8): the player it waited on left,
/// or the resource is stopping. [`crate::Runtime`] logs it as a debug line, not as an error.
pub(crate) const QUIET: &str = "(ended quietly) ";

/// `error`, raised while `resource` ran, as `server.lua line 3: attempt to index a nil value`.
pub fn describe(resource: &str, error: &Error) -> String {
    let (text, syntax) = match error {
        Error::CallbackError { cause, .. } => return describe(resource, cause),
        Error::WithContext { cause, .. } => return describe(resource, cause),
        Error::SyntaxError { message, .. } => (message.clone(), true),
        Error::RuntimeError(message) => (message.clone(), false),
        Error::MemoryError(_) => {
            return "it used more than 16 MiB of memory; keep less in tables".to_owned();
        }
        Error::ExternalError(error) => return error.to_string(),
        other => (other.to_string(), false),
    };
    if text.contains("resource instruction limit") {
        return "a script ran too long without returning (100,000 instructions); \
                move long work into Thread.Create and Thread.Wait between steps"
            .to_owned();
    }
    let first = text.lines().next().unwrap_or_default();
    let prefix = format!("{resource}/");
    if let Some(rest) = first.strip_prefix(&prefix)
        && let Some((file, rest)) = rest.split_once(':')
        && let Some((line, message)) = rest.split_once(':')
        && let Ok(line) = line.parse::<usize>()
    {
        let message = message.trim();
        return if syntax {
            format!("{file} line {line}: this is not valid Pluto: {message}")
        } else {
            format!("{file} line {line}: {message}{}", method_hint(message))
        };
    }
    first.to_owned()
}

/// What to add when a script called a function of `table` as a table's method, as Pluto's own
/// documentation writes it: ROME VI's tables have no metatable of their own.
fn method_hint(message: &str) -> String {
    let method = message
        .strip_prefix("attempt to call a nil value (method '")
        .and_then(|rest| rest.split('\'').next());
    match method {
        Some(name) if allowed::TABLE.contains(&name) => {
            format!("; ROME VI's tables have no methods: write table.{name}(t, ...)")
        }
        _ => String::new(),
    }
}

/// `error` from compiling `source`; a syntax error on a line that has one of Pluto's keywords as
/// a word of its own says so, and what to do in the resource's language mode: Pluto's message
/// does not name the keyword.
pub(crate) fn explain_syntax(error: Error, source: &[u8], compatible: bool) -> Error {
    let Error::SyntaxError {
        message,
        incomplete_input,
    } = &error
    else {
        return error;
    };
    let hint = line_of(message)
        .and_then(|line| {
            source
                .split(|byte| *byte == b'\n')
                .nth(line.checked_sub(1)?)
        })
        .and_then(|line| lex::keyword_in(&String::from_utf8_lossy(line)));
    let Some(word) = hint else {
        return error;
    };
    let hint = if compatible {
        format!(
            "this resource is in compatible mode (its manifest), where '{word}' is a plain name: \
             write pluto_{word}, or remove compatible_mode"
        )
    } else {
        format!(
            "'{word}' is a keyword of Pluto: rename it, or put compatible_mode 'on' in the \
             manifest to write this resource as plain Lua"
        )
    };
    Error::SyntaxError {
        message: format!("{message}. {hint}"),
        incomplete_input: *incomplete_input,
    }
}

/// The line a syntax error names: `resource/file.pluto:12: ...`.
fn line_of(message: &str) -> Option<usize> {
    message
        .split(':')
        .skip(1)
        .find_map(|part| part.parse().ok())
}

/// What `error` says, without its traceback: for a script that raises it again.
pub(crate) fn message(error: &Error) -> String {
    match error {
        Error::CallbackError { cause, .. } | Error::WithContext { cause, .. } => message(cause),
        Error::RuntimeError(text) | Error::SyntaxError { message: text, .. } => text
            .split("\nstack traceback:")
            .next()
            .unwrap_or_default()
            .to_owned(),
        other => other.to_string(),
    }
}

/// A hook handler's `error` as [`in_handler`] gives it, then its traceback (1.7).
pub(crate) fn with_traceback(resource: &str, place: &str, error: &Error) -> String {
    let line = in_handler(resource, place, error);
    match traceback(error) {
        Some(traceback) => format!("{line}\n{traceback}"),
        None => line,
    }
}

fn traceback(error: &Error) -> Option<String> {
    match error {
        Error::CallbackError { traceback, cause } => {
            traceback_of_text(traceback).or_else(|| self::traceback(cause))
        }
        Error::WithContext { cause, .. } => traceback(cause),
        Error::RuntimeError(text) => traceback_of_text(text),
        _ => None,
    }
}

fn traceback_of_text(text: &str) -> Option<String> {
    text.find("stack traceback:")
        .map(|at| text[at..].trim_end().to_owned())
}

/// A handler's or a callback's `error`: where it ran (`resource/place`), then the file and line
/// as [`describe`] gives them, as for a failed start.
pub(crate) fn in_handler(resource: &str, place: &str, error: &Error) -> String {
    format!("{resource}/{place}: {}", describe(resource, error))
}

#[cfg(test)]
mod tests {
    use super::{describe, explain_syntax, in_handler};

    #[test]
    fn failures_name_the_file_and_line() {
        let runtime = mlua::Error::runtime("chat/server.lua:3: attempt to index a nil value");
        assert_eq!(
            describe("chat", &runtime),
            "server.lua line 3: attempt to index a nil value"
        );
        let syntax = mlua::Error::SyntaxError {
            message: "chat/client/main.lua:1: <name> expected near '('".into(),
            incomplete_input: false,
        };
        assert_eq!(
            describe("chat", &syntax),
            "client/main.lua line 1: this is not valid Pluto: <name> expected near '('"
        );
        assert!(
            describe("chat", &mlua::Error::runtime("resource instruction limit"))
                .contains("Thread.Create")
        );
        assert_eq!(describe("chat", &mlua::Error::runtime("plain")), "plain");
    }

    #[test]
    fn a_handler_s_failure_names_where_it_ran_then_the_file_and_line() {
        let runtime = mlua::Error::CallbackError {
            traceback: String::new(),
            cause: std::sync::Arc::new(mlua::Error::runtime(
                "chat/server.lua:3: attempt to index a nil value",
            )),
        };
        assert_eq!(
            in_handler("chat", "chatMessage", &runtime),
            "chat/chatMessage: server.lua line 3: attempt to index a nil value"
        );
    }

    #[test]
    fn a_syntax_error_beside_a_keyword_names_the_way_out_of_each_mode() {
        let source = b"local a = 1\nreturn new(1)";
        let error = |line: usize| mlua::Error::SyntaxError {
            message: format!("chat/server.pluto:{line}: function arguments expected near '<eof>'"),
            incomplete_input: true,
        };
        let shown = describe("chat", &explain_syntax(error(2), source, false));
        assert_eq!(
            shown,
            "server.pluto line 2: this is not valid Pluto: function arguments expected near \
             '<eof>'. 'new' is a keyword of Pluto: rename it, or put compatible_mode 'on' in the \
             manifest to write this resource as plain Lua"
        );
        let shown = describe("chat", &explain_syntax(error(2), source, true));
        assert!(shown.contains("write pluto_new"), "{shown}");
        // A line without one, and an error that is not about syntax, stay as they are.
        let shown = describe("chat", &explain_syntax(error(1), source, false));
        assert!(!shown.contains("keyword"), "{shown}");
        let runtime = mlua::Error::runtime("chat/server.pluto:2: x");
        assert_eq!(
            describe("chat", &explain_syntax(runtime, source, false)),
            "server.pluto line 2: x"
        );
    }

    #[test]
    fn a_table_called_as_an_object_is_told_the_function() {
        let called = |name: &str| {
            let text = format!("chat/a.lua:1: attempt to call a nil value (method '{name}')");
            describe("chat", &mlua::Error::runtime(text))
        };
        assert!(called("insert").ends_with("write table.insert(t, ...)"));
        assert!(called("fly").ends_with("(method 'fly')"));
    }
}
