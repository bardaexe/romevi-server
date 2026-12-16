// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hooks put in place: the game's calls patched once, while the runtime attaches.

use super::handlers::{damage, explosion_create, explosion_request, fire, projectile, shot};
use super::sites::{self, FIRES, Target};
use super::{Error, INSTALLED, Report};
use crate::image::Image;

/// Patch the game. Only possible while the runtime is attaching the framework; once per process.
pub fn install(image: &Image) -> Result<Report, Error> {
    INSTALLED.set(()).map_err(|_| Error::Installed)?;
    let host = image.host();
    let mut report = Report::default();
    let mut tally = |name: &'static str, site: u64, code: i32| {
        if code == 0 {
            report.patched += 1;
        } else {
            report.refused.push((name, site));
        }
    };

    // SAFETY: the runtime checks the prologue bytes before patching; `damage` only reads the
    // registers it is given and writes the two fields documented in `sites::field`.
    let code = unsafe {
        (host.hook)(
            image.at(sites::DAMAGE),
            sites::DAMAGE_PROLOGUE.as_ptr(),
            sites::DAMAGE_PROLOGUE.len(),
            damage,
        )
    };
    tally("damage", sites::DAMAGE, code);

    let replaced: [(Target, u64); 6] = [
        (
            sites::EXPLOSION_REQUEST,
            explosion_request as *const () as u64,
        ),
        (
            sites::EXPLOSION_CREATE,
            explosion_create as *const () as u64,
        ),
        (FIRES[0], fire::<0> as *const () as u64),
        (FIRES[1], fire::<1> as *const () as u64),
        (FIRES[2], fire::<2> as *const () as u64),
        (FIRES[3], fire::<3> as *const () as u64),
    ];
    for (target, replacement) in replaced {
        for &site in target.sites {
            // SAFETY: the runtime checks the call at `site` goes to the target; each replacement
            // has the target's arguments and result and calls it unless the policy blocks.
            let code =
                unsafe { (host.replace)(image.at(site), image.at(target.offset), replacement) };
            tally(target.name, site, code);
        }
    }

    let observed: [(Target, romevi_abi::Before); 2] =
        [(sites::PROJECTILE, projectile), (sites::SHOT, shot)];
    for (target, before) in observed {
        for &site in target.sites {
            // SAFETY: as above; the before-hooks only read.
            let code = unsafe { (host.redirect)(image.at(site), image.at(target.offset), before) };
            tally(target.name, site, code);
        }
    }
    Ok(report)
}
