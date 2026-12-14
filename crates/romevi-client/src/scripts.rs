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
use romevi_session::natives;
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
    let mut frame = crate::ingame::frame();
    // The API objects a run is given are this game's handles for them.
    for packet in &mut frame.packets {
        if let romevi_session::packet::ToClient::Run { args, .. } = packet {
            // SAFETY: the caller's promise for the thread and scope.
            unsafe { crate::natives::arrive(image, args) };
        }
    }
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

/// Who asked, when the runtime does not say (operation 0).
const SCRIPT: &str = "a client script";

/// What a script's native call comes to: checked against the table, laid out, run.
fn run(resource: &str, hash: u64, args: &[Value]) -> Result<Vec<Value>, String> {
    let native = natives::table()
        .by_hash(hash)
        .ok_or_else(|| "this game build has no such native".to_owned())?;
    let image = IMAGE.get();
    if image.is_null() {
        // Checked all the same, so the script sees its own mistake first.
        let mut scratch = natives::Scratch::heap(native.scratch_bytes());
        natives::marshal(native, args, &mut scratch).map_err(|failure| failure.to_string())?;
        return Err("natives run only from the game's frame".into());
    }
    // SAFETY: `IMAGE` is set only inside `tick`, whose caller promises the thread and the
    // scope, and the reference outlives it.
    unsafe { crate::natives::execute(&*image, resource, native, args) }
}

/// The Lua runtime's way into the game (`romevi_script_plugin::native::NativeBridge`):
/// operation 1 runs the native `value` names for a resource, with `{"resource": …, "args":
/// […]}` as `input`, and writes its results to `output` as a JSON array, or `{"error": …}`
/// with the game's reason; operation 0 is the same with the arguments alone. Nothing else is
/// offered.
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
    run: impl Fn(&str, u64, &[Value]) -> Result<Vec<Value>, String>,
) -> isize {
    #[derive(serde::Deserialize)]
    struct Named {
        resource: String,
        args: Vec<Value>,
    }
    let (resource, args) = match operation {
        0 => match serde_json::from_slice::<Vec<Value>>(input) {
            Ok(args) => (SCRIPT.to_owned(), args),
            Err(_) => return -1,
        },
        1 => match serde_json::from_slice::<Named>(input) {
            // The name is only a label for errors and the log; one that is not a resource's
            // name is not used.
            Ok(named) => match romevi_session::resource::check_name(&named.resource) {
                Ok(()) => (named.resource, named.args),
                Err(_) => (SCRIPT.to_owned(), named.args),
            },
            Err(_) => return -1,
        },
        _ => return -1,
    };
    let reply = match run(&resource, value, &args) {
        Ok(results) => Value::Array(results),
        Err(error) => {
            tracing::debug!("a native of {resource} was refused: {error}");
            serde_json::json!({ "error": error })
        }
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
            let error = run("hud", hash, &args).unwrap_err();
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn the_runtime_gets_json_back_or_the_game_s_reason() {
        let mut output = [0u8; 96];
        let game = |resource: &str, hash: u64, args: &[Value]| {
            if hash == 7 {
                Ok(vec![
                    json!(args.len()),
                    json!({"x": 1.0, "y": 2.0, "z": 3.0}),
                ])
            } else {
                Err(format!("NATIVE: refused for {resource}"))
            }
        };
        let reply = |written: isize, output: &[u8]| {
            serde_json::from_slice::<Value>(&output[..usize::try_from(written).unwrap()]).unwrap()
        };
        // The resource named (operation 1), or not (operation 0).
        let written = answer(
            1,
            7,
            br#"{"resource":"hud","args":[1,"a"]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!([2, {"x": 1.0, "y": 2.0, "z": 3.0}])
        );
        let written = answer(0, 7, b"[1,\"a\"]", &mut output, game);
        assert_eq!(reply(written, &output)[0], 2);
        // A refusal comes back with its reason, naming who asked.
        let written = answer(1, 8, br#"{"resource":"hud","args":[]}"#, &mut output, game);
        assert_eq!(
            reply(written, &output),
            json!({"error": "NATIVE: refused for hud"})
        );
        let written = answer(0, 8, b"[]", &mut output, game);
        assert_eq!(
            reply(written, &output),
            json!({"error": "NATIVE: refused for a client script"})
        );
        // A name that is no resource's is not used as one.
        let written = answer(
            1,
            8,
            br#"{"resource":"../x y","args":[]}"#,
            &mut output,
            game,
        );
        assert_eq!(
            reply(written, &output),
            json!({"error": "NATIVE: refused for a client script"})
        );
        assert_eq!(answer(0, 7, b"not json", &mut output, game), -1);
        assert_eq!(answer(1, 7, b"[]", &mut output, game), -1);
        // Too long for the runtime's buffer, and the operations this game does not offer.
        assert_eq!(answer(0, 7, b"[]", &mut output[..4], game), -1);
        assert_eq!(answer(3, 7, b"[]", &mut output, game), -1);
        assert_eq!(answer(4, 0, b"[\"res\"]", &mut output, game), -1);
    }
}
