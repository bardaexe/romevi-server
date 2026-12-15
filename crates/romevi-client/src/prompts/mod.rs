//! The game's key prompts (`docs/design/KEY-PROMPTS.md`): the framework hooks the title's icon
//! movie and icon class lookups (`romevi_game::prompts`) at attach. `ROMEVI_KEY_PROMPTS=0` leaves
//! the runtime's prompts as they are; `ROMEVI_PROMPTS_TRACE=1` logs what the hooks see.

use romevi_game::callhook::Entry;
use romevi_game::image::Image;
use romevi_game::prompts::{self as hooks, InMemory, Prompts};

/// Passes everything on: the hooks only log (the trace with key prompts off).
struct Passive;

impl Prompts for Passive {
    fn handed_over(&self, _tag: &str, _address: usize, _bytes: &[u8]) {}

    fn serve(
        &self,
        _name: &str,
        _memory: &InMemory,
        _read: &dyn Fn(usize, usize) -> Option<Box<[u8]>>,
    ) -> Option<&'static [u8]> {
        None
    }

    fn lookup(&self, _name: &[u8]) -> [Option<&'static [u8]>; 2] {
        [None, None]
    }
}

static PASSIVE: Passive = Passive;

fn switch(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

/// Places the hooks, when the switches ask for them. Called once from attach, before the title
/// runs; a refusal leaves the runtime's prompts.
pub fn install(image: &Image) {
    let trace = switch(hooks::TRACE);
    if !switch(crate::settings::KEY_PROMPTS) && !trace {
        tracing::info!("prompts: off (ROMEVI_KEY_PROMPTS=0); the runtime's prompts stay");
        return;
    }
    // SAFETY: attach runs before any title thread, on the supported build.
    match unsafe { hooks::install(image, &PASSIVE, trace) } {
        Ok(placed) => tracing::info!(
            "prompts: hook placed ({}){}",
            match placed.lookup {
                Entry::Title => "plain",
                Entry::NearJump(_) | Entry::AbsoluteJump(_) => "chained",
            },
            if trace { "; tracing only" } else { "" }
        ),
        Err(refused) => {
            tracing::warn!("prompts: not placed, the runtime's prompts stay: {refused}")
        }
    }
}
