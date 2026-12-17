// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A forward's calls to the router: asking for it, renewing it and taking it back.
use super::{
    DESCRIPTION, Mapping, ONLY_PERMANENT, PERMANENT, Problem,
    soap::{Fault, call, tag},
};

impl Mapping {
    /// Asks for the forward (again: a renewal is the same call). A router that only takes
    /// forwards without an end gets one.
    pub(super) fn add(&mut self) -> Result<(), Fault> {
        match self.add_for(self.lease) {
            Err(Fault::Refused(Some(ONLY_PERMANENT), _)) => {
                self.lease = PERMANENT;
                self.add_for(PERMANENT)
            }
            other => other,
        }
    }

    fn add_for(&self, lease: u32) -> Result<(), Fault> {
        let (external, internal) = (self.port.to_string(), self.inside.1.to_string());
        let client = self.inside.0.to_string();
        call(
            &self.router,
            "AddPortMapping",
            &[
                ("NewRemoteHost", ""),
                ("NewExternalPort", &external),
                ("NewProtocol", "UDP"),
                ("NewInternalPort", &internal),
                ("NewInternalClient", &client),
                ("NewEnabled", "1"),
                ("NewPortMappingDescription", DESCRIPTION),
                ("NewLeaseDuration", &lease.to_string()),
            ],
        )
        .map(|_| ())
    }

    /// Whether the router forwards this port to this PC's server port already.
    pub(super) fn ours_already(&self) -> bool {
        let external = self.port.to_string();
        call(
            &self.router,
            "GetSpecificPortMappingEntry",
            &[
                ("NewRemoteHost", ""),
                ("NewExternalPort", &external),
                ("NewProtocol", "UDP"),
            ],
        )
        .ok()
        .is_some_and(|answer| {
            tag(&answer, "NewInternalClient").map(str::trim) == Some(&self.inside.0.to_string())
                && tag(&answer, "NewInternalPort").map(str::trim)
                    == Some(&self.inside.1.to_string())
        })
    }

    /// Renews the forward before its lease ends.
    pub(crate) fn renew(&mut self) -> Result<(), Problem> {
        if self.kept || self.lease == PERMANENT {
            return Ok(());
        }
        self.add()
            .map_err(|fault| Problem::Refused(fault.to_string()))
    }

    /// Takes the forward back, unless it was there before.
    pub(crate) fn close(&self) {
        if self.kept {
            return;
        }
        let external = self.port.to_string();
        let _ = call(
            &self.router,
            "DeletePortMapping",
            &[
                ("NewRemoteHost", ""),
                ("NewExternalPort", &external),
                ("NewProtocol", "UDP"),
            ],
        );
    }
}
