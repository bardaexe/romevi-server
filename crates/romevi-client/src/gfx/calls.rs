// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The in-game functions' calls of the game movies (`romevi_session::gfx::calls`), read and
//! answered.

use romevi_session::gfx::calls;
use serde_json::Value;

use super::STATE;

/// An in-game function's call `which` for `resource` (`Game::gfx` of the Lua runtime): its
/// answer, or why not.
pub(crate) fn local(resource: &str, which: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let mut state = STATE.lock().map_err(|error| error.to_string())?;
    let movies = state.movies()?;
    let id = args
        .first()
        .and_then(Value::as_u64)
        .and_then(|id| u32::try_from(id).ok())
        .ok_or("a game movie call names no movie")?;
    let text = |at: usize| {
        args.get(at)
            .and_then(Value::as_str)
            .ok_or("a game movie call is malformed")
    };
    match which {
        calls::CREATE => movies
            .create(resource, id, text(1)?, place(&args[1..])?)
            .map(|made| {
                if made {
                    Vec::new()
                } else {
                    vec![Value::Bool(false)]
                }
            }),
        calls::PLACE => movies
            .place(resource, id, place(args)?)
            .map(|()| Vec::new()),
        calls::SHOW => {
            let shown = args.get(1).and_then(Value::as_bool).unwrap_or(true);
            movies.show(resource, id, shown).map(|()| Vec::new())
        }
        calls::SET => {
            let value = args.get(2).cloned().unwrap_or(Value::Null);
            movies
                .set(resource, id, text(1)?, value)
                .map(|()| Vec::new())
        }
        calls::GET => movies.get(resource, id, text(1)?).map(|value| vec![value]),
        calls::CALL => {
            let rest = args.get(2..).unwrap_or_default();
            movies
                .call(resource, id, text(1)?, rest)
                .map(|value| vec![value])
        }
        calls::DELETE => Ok(vec![Value::Bool(movies.delete(resource, id))]),
        _ => Err("no such game movie call".into()),
    }
}

/// The place in `args` after the movie's number: x, y, width, height, order.
fn place(args: &[Value]) -> Result<calls::Place, String> {
    let number = |at: usize| {
        args.get(at)
            .and_then(Value::as_f64)
            .ok_or("a game movie's place is malformed")
    };
    let order = args
        .get(5)
        .and_then(Value::as_i64)
        .ok_or("a game movie's place is malformed")?;
    let place = calls::Place {
        rect: [number(1)?, number(2)?, number(3)?, number(4)?],
        order,
    };
    match place.problem() {
        Some(why) => Err(why),
        None => Ok(place),
    }
}
