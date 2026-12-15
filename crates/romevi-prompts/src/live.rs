// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The live icons: small AVM2 classes the framework's icon movie defines, one per icon number
//! (`romevi_live.Icon<N>`), which the title is given in place of its own icon classes.
//!
//! A live icon is a sprite with one child. Every frame it asks the UI runtime for the class
//! named by its probe (`romevi_probe.I<N>`), which the framework's lookup hook answers with the
//! class to show now (a key cap, the Xbox or the PlayStation picture). When the answer differs
//! from the class it shows, it removes its child and constructs and adds one of the new class;
//! otherwise it does nothing more than the lookup and a comparison. An answer that is not a
//! class keeps what is shown. Its frame listener is weak, so a live icon taken off the screen is
//! not kept alive by it.
//!
//! The way the classes are compiled (the base's ancestry, the weak `enterFrame` listener, a
//! constructor that runs the frame handler at once) follows VODKA's live icons
//! (`crates/larp-game/src/prompts.rs`, `live_base`), GPL-3.0-or-later; the probe that answers a
//! class to construct, in place of prebuilt children made visible, is ROME VI's.

use crate::formats::abc::{Abc, Body, Code, SPRITE_ASSET_ANCESTRY};

/// The package of the live classes and the base they share.
pub const LIVE_BASE: &[u8] = b"romevi_live.Icon";
/// The live class of an icon number: `romevi_live.Icon<N>`.
#[must_use]
pub fn live_class(number: u32) -> Vec<u8> {
    [LIVE_BASE, number.to_string().as_bytes()].concat()
}

/// The name a live icon looks up every frame: `romevi_probe.I<N>`.
pub const PROBE: &[u8] = b"romevi_probe.I";
#[must_use]
pub fn probe(number: u32) -> Vec<u8> {
    [PROBE, number.to_string().as_bytes()].concat()
}

/// Defines the live base class and a live class for each of `numbers` in `abc`.
pub fn live_classes(abc: &mut Abc, numbers: &[u32]) -> Option<()> {
    let sprite = abc.ancestry(&SPRITE_ASSET_ANCESTRY[..6]);
    let base = abc.class_name(LIVE_BASE)?;
    let probe_slot = abc.qname(b"", b"romeviProbe");
    let shown_slot = abc.qname(b"", b"romeviShown");
    let child_slot = abc.qname(b"", b"romeviChild");
    let frame = abc.qname(b"", b"romeviFrame");
    let add_child = abc.qname(b"", b"addChild");
    let remove_child = abc.qname(b"", b"removeChild");
    let add_listener = abc.qname(b"", b"addEventListener");
    let enter_frame = abc.string(b"enterFrame");
    let domain = abc.qname(b"flash.system", b"ApplicationDomain");
    let current_domain = abc.qname(b"", b"currentDomain");
    let get_definition = abc.qname(b"", b"getDefinition");

    // constructor(probe): keep the probe, listen to every frame (weakly), show the first class.
    let constructor = Body {
        parameters: 1,
        max_stack: 8,
        locals: 2,
        code: Code::new()
            .getlocal(0)
            .pushscope()
            .getlocal(0)
            .constructsuper(0)
            .getlocal(0)
            .getlocal(1)
            .setproperty(probe_slot)
            .getlocal(0)
            .pushstring(enter_frame)
            .getlocal(0)
            .getproperty(frame)
            .pushfalse()
            .pushbyte(0)
            .pushtrue()
            .callpropvoid(add_listener, 5)
            .getlocal(0)
            .pushnull()
            .callpropvoid(frame, 1)
            .returnvoid(),
    };
    // romeviFrame(event): the class the probe answers; nothing more when it is the one shown
    // or no class; else the child is replaced by one of it.
    let on_frame = Body {
        parameters: 1,
        max_stack: 6,
        locals: 3,
        code: Code::new()
            .getlocal(0)
            .pushscope()
            .getlex(domain)
            .getproperty(current_domain)
            .getlocal(0)
            .getproperty(probe_slot)
            .callproperty(get_definition, 1)
            .setlocal(2)
            .getlocal(2)
            .getlocal(0)
            .getproperty(shown_slot)
            .strictequals()
            .when(Code::new().returnvoid())
            .getlocal(2)
            .pushnull()
            .equals()
            .when(Code::new().returnvoid())
            .getlocal(0)
            .getlocal(2)
            .setproperty(shown_slot)
            .getlocal(0)
            .getproperty(child_slot)
            .pushnull()
            .equals()
            .unless(
                Code::new()
                    .getlocal(0)
                    .getlocal(0)
                    .getproperty(child_slot)
                    .callpropvoid(remove_child, 1),
            )
            .getlocal(0)
            .getlocal(2)
            .construct(0)
            .setproperty(child_slot)
            .getlocal(0)
            .getlocal(0)
            .getproperty(child_slot)
            .callpropvoid(add_child, 1)
            .returnvoid(),
    };
    abc.class(
        base,
        &sprite,
        constructor,
        &[probe_slot, shown_slot, child_slot],
        vec![(frame, on_frame)],
    )?;

    let mut ancestry = sprite.clone();
    ancestry.push(base);
    for &number in numbers {
        let name = abc.class_name(&live_class(number))?;
        let probe = abc.string(&probe(number));
        let constructor = Body {
            parameters: 0,
            max_stack: 2,
            locals: 1,
            code: Code::new()
                .getlocal(0)
                .pushscope()
                .getlocal(0)
                .pushstring(probe)
                .constructsuper(1)
                .returnvoid(),
        };
        abc.class(name, &ancestry, constructor, &[], Vec::new())?;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::{live_class, live_classes, probe};
    use crate::formats::abc::Abc;

    #[test]
    fn each_live_class_names_its_probe_and_the_frame_handler_branches_over_whole_blocks() {
        let mut abc = Abc::new();
        live_classes(&mut abc, &[30, 4]).unwrap();
        let body = abc.do_abc().unwrap();
        let has = |text: &[u8]| body.windows(text.len()).any(|window| window == text);
        for text in [
            &b"romevi_probe.I30"[..],
            b"romevi_probe.I4",
            b"Icon30",
            b"Icon4",
            b"removeChild",
            b"getDefinition",
            b"enterFrame",
        ] {
            assert!(has(text), "{}", String::from_utf8_lossy(text));
        }
        // `iffalse +1` over a `returnvoid`, twice; `iftrue` over the removal of the child
        // (getlocal0, getlocal0, getproperty u30, callpropvoid u30 u30: 7 bytes here).
        assert!(has(&[0x12, 1, 0, 0, 0x47, 0xD2]));
        assert!(has(&[0x12, 1, 0, 0, 0x47, 0xD0]));
        assert!(has(&[0x11, 7, 0, 0, 0xD0, 0xD0, 0x66]));
        assert_eq!(live_class(30), b"romevi_live.Icon30");
        assert_eq!(probe(59), b"romevi_probe.I59");
    }
}
