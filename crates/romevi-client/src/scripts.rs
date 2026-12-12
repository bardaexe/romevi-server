//! Lua in this game: the in-game functions servers send (`crate::ingame`), and the FiveM-style
//! scripts of resources that set `legacy_client_scripts 'yes'`.
//!
//! The Lua runtime (`romevi-lua.dll`) is loaded when the server first sends an in-game
//! function, and (a second state of it) when it has a legacy resource. The session thread
//! downloads the legacy resources' scripts and carries their events (`Scripts`); the game's
//! main thread runs both once per frame (`tick`), and their natives run at once in this game
//! through `bridge`, checked like the ones the server sends.

use std::cell::{Cell, RefCell};

use romevi_game::image::Image;
use romevi_script_loader::functions::Functions;
use romevi_script_loader::host::{self, network::Network, runtime::Host};
use romevi_session::natives::{self, RESULT_CELLS};
use romevi_session::resource::Event;
use romevi_session::{Connection, Error};
use serde_json::Value;

/// The session thread's half.
#[derive(Default)]
pub struct Scripts {
    network: Option<Network>,
    /// The connection refused the scripts once: not asked again until it is taken back.
    off: bool,
}

impl Scripts {
    pub fn new() -> Self {
        host::register_logger(|resource, message| tracing::info!("[{resource}] {message}"));
        Self {
            network: None,
            off: !host::wanted(),
        }
    }

    /// One turn after a synchronisation that brought `events`. Errors are the connection's.
    pub fn turn(&mut self, connection: &mut Connection, events: &[Event]) -> Result<(), Error> {
        if self.off {
            return Ok(());
        }
        if self.network.is_none() {
            let Some(home) = crate::settings::home() else {
                self.off = true;
                return Ok(());
            };
            match Network::connect(connection, &home) {
                Ok(network) => self.network = Some(network),
                Err(error) => {
                    tracing::warn!("legacy client scripts are off: {error}");
                    self.off = true;
                    return Err(error);
                }
            }
        }
        match &mut self.network {
            Some(network) => network.exchange(connection, events),
            None => Ok(()),
        }
    }

    /// The connection was lost and taken back: the scripts start over, as the server did.
    pub fn reconnected(&mut self) {
        self.network = None;
        self.off = !host::wanted();
    }
}

thread_local! {
    /// The Lua runtime's hosts. They never leave the game's main thread.
    static HOST: RefCell<Host> = RefCell::new(Host::default());
    static FUNCTIONS: RefCell<Functions> = RefCell::new(Functions::default());
    /// The game the scripts' natives run in, for the length of one `tick`.
    static IMAGE: Cell<*const Image> = const { Cell::new(std::ptr::null()) };
}

/// Run the Lua frame: in-game functions, then legacy scripts. Once per frame, from the
/// features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub unsafe fn tick(image: &Image) {
    IMAGE.set(image);
    let frame = crate::ingame::frame();
    let functions = FUNCTIONS.with(|functions| match functions.try_borrow_mut() {
        Ok(mut functions) => {
            if frame.reset {
                functions.close();
            }
            Some(functions.turn(Some(bridge), frame.packets, frame.functions, &frame.keys))
        }
        Err(_) => None,
    });
    let legacy = HOST.with(|host| match host.try_borrow_mut() {
        Ok(mut host) => Some(host.tick(Some(bridge), frame.legacy)),
        Err(_) => None,
    });
    IMAGE.set(std::ptr::null());
    for (taker, turn) in [
        (crate::ingame::Taker::Function, functions),
        (crate::ingame::Taker::Legacy, legacy),
    ] {
        let Some(turn) = turn else { continue };
        for error in &turn.errors {
            tracing::warn!("client script: {error}");
        }
        crate::ingame::said(taker, turn.packets, turn.pages);
    }
}

/// What a script's native call comes to: checked against the table, laid out, run.
fn run(hash: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let native = natives::table()
        .by_hash(hash)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    let call = natives::marshal(native, args)?;
    let image = IMAGE.get();
    if image.is_null() {
        return Err("natives run only from the game's frame".into());
    }
    // SAFETY: `IMAGE` is set only inside `tick`, whose caller promises the thread and the
    // scope, and the reference outlives it. The cells are laid out by `marshal` for this
    // native's parameters; its pointers point into `call`, which lives past the read.
    let cells: [u64; RESULT_CELLS] =
        unsafe { romevi_game::natives::invoke(&*image, native.hash, native.offset, &call.cells) }
            .map_err(|refused| crate::natives::faulted(native, refused))?;
    Ok(call.results(&cells))
}

/// The Lua runtime's way into the game (`romevi_script_plugin::native::NativeBridge`):
/// operation 0 runs the native `value` names with the JSON arguments in `input`, and writes
/// its results as JSON to `output`. Nothing else is offered.
unsafe extern "C" fn bridge(
    operation: u32,
    value: u64,
    input: *const u8,
    input_len: usize,
    output: *mut u8,
    capacity: usize,
) -> isize {
    if input.is_null() || output.is_null() {
        return -1;
    }
    // SAFETY: the runtime passes two live, initialised, disjoint buffers of these lengths
    // for the length of the call.
    let (input, output) = unsafe {
        (
            std::slice::from_raw_parts(input, input_len),
            std::slice::from_raw_parts_mut(output, capacity),
        )
    };
    answer(operation, value, input, output, run)
}

/// `bridge` without the game: `run` is what runs a native.
fn answer(
    operation: u32,
    value: u64,
    input: &[u8],
    output: &mut [u8],
    run: impl Fn(u64, &[Value]) -> Result<Vec<Value>, String>,
) -> isize {
    let reply = match operation {
        0 => {
            let Ok(args) = serde_json::from_slice::<Vec<Value>>(input) else {
                return -1;
            };
            match run(value, &args) {
                Ok(results) => results,
                Err(error) => {
                    tracing::debug!("a client script's native was refused: {error}");
                    return -1;
                }
            }
        }
        _ => return -1,
    };
    match serde_json::to_vec(&reply) {
        Ok(bytes) if bytes.len() <= output.len() => {
            output[..bytes.len()].copy_from_slice(&bytes);
            isize::try_from(bytes.len()).unwrap_or(-1)
        }
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_script_s_native_is_checked_like_the_server_s_before_the_game_is_touched() {
        // Outside the frame there is no game to run in; the checks come first all the same.
        let heading = natives::table().find("SET_ENTITY_HEADING").unwrap().hash;
        for (hash, args, why) in [
            (1, vec![], "no such native"),
            (
                heading,
                vec![json!(0x7FF6_1234_5678u64), json!(1.0)],
                "argument 1",
            ),
            (
                heading,
                vec![json!(null), json!(90.0)],
                "only from the game's frame",
            ),
        ] {
            let error = run(hash, &args).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn the_runtime_gets_json_back_or_a_refusal() {
        let mut output = [0u8; 64];
        let game = |hash: u64, args: &[Value]| {
            if hash == 7 {
                Ok(vec![
                    json!(args.len()),
                    json!({"x": 1.0, "y": 2.0, "z": 3.0}),
                ])
            } else {
                Err("no such native".to_owned())
            }
        };
        let written = answer(0, 7, b"[1,\"a\"]", &mut output, game);
        assert_eq!(
            serde_json::from_slice::<Value>(&output[..usize::try_from(written).unwrap()]).unwrap(),
            json!([2, {"x": 1.0, "y": 2.0, "z": 3.0}])
        );
        assert_eq!(answer(0, 8, b"[]", &mut output, game), -1);
        assert_eq!(answer(0, 7, b"not json", &mut output, game), -1);
        // Too long for the runtime's buffer, and the operations this game does not offer.
        assert_eq!(answer(0, 7, b"[]", &mut output[..4], game), -1);
        assert_eq!(answer(3, 7, b"[]", &mut output, game), -1);
        assert_eq!(answer(4, 0, b"[\"res\"]", &mut output, game), -1);
    }
}
