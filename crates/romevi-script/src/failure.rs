//! A script's failure in words for its author: which file, which line, what went wrong.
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
            return "it used more than 16 MiB of memory; keep less in Lua tables".to_owned();
        }
        Error::ExternalError(error) => return error.to_string(),
        other => (other.to_string(), false),
    };
    if text.contains("resource instruction limit") {
        return "a script ran too long without returning (100,000 Lua instructions); \
                move long work into CreateThread and Wait between steps"
            .to_owned();
    }
    if text.contains("top-level scripts cannot Wait") {
        return "a script called Wait outside CreateThread; only threads can wait".to_owned();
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
            format!("{file} line {line}: this is not valid Lua: {message}")
        } else {
            format!("{file} line {line}: {message}")
        };
    }
    first.to_owned()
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
    use super::{describe, in_handler};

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
            "client/main.lua line 1: this is not valid Lua: <name> expected near '('"
        );
        assert!(
            describe("chat", &mlua::Error::runtime("resource instruction limit"))
                .contains("CreateThread")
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
}
