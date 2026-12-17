// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Notices and the objective line.
use std::time::{Duration, Instant};

use romevi_session::gameui as wire;
use romevi_session::packet::ToClient;

use super::NOTICES_PER_SECOND;
use super::registry::{Refused, Registry};
use super::view::View;

impl Registry {
    // --- Notices --------------------------------------------------------------------------

    /// A notice for `player`: `'gone'`, `'unsupported'` or `'limit'` (past
    /// [`NOTICES_PER_SECOND`]) when not sent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn notify(
        &mut self,
        view: &dyn View,
        now: Instant,
        player: u64,
        kind: &str,
        title: &str,
        text: &str,
        ms: Option<u32>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        let state = self.player(player);
        if !state.support().notices {
            return Err("unsupported");
        }
        while state
            .notices
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(1))
        {
            state.notices.pop_front();
        }
        if state.notices.len() >= NOTICES_PER_SECOND {
            return Err("limit");
        }
        state.notices.push_back(now);
        self.send(
            player,
            ToClient::UiNotice {
                kind: kind.to_owned(),
                title: wire::clean(title, wire::MAX_LABEL),
                text: wire::clean(text, wire::MAX_TEXT),
                ms: ms.map(|ms| ms.clamp(wire::MIN_NOTICE_MS, wire::MAX_NOTICE_MS)),
            },
        );
        Ok(())
    }

    /// Take down `player`'s notices, of one kind or all.
    pub(crate) fn clear_notices(
        &mut self,
        view: &dyn View,
        player: u64,
        kind: Option<&str>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        if !self.player(player).support().notices {
            return Err("unsupported");
        }
        self.send(
            player,
            ToClient::UiNoticeClear {
                kind: kind.map(str::to_owned),
            },
        );
        Ok(())
    }

    /// `player`'s objective line (none clears it).
    pub(crate) fn objective(
        &mut self,
        view: &dyn View,
        player: u64,
        text: Option<&str>,
    ) -> Result<(), Refused> {
        view.player(player).ok_or("gone")?;
        if !self.player(player).support().objective {
            return Err("unsupported");
        }
        self.send(
            player,
            ToClient::UiObjective {
                text: text
                    .map(|text| wire::clean(text, wire::MAX_TEXT))
                    .filter(|text| !text.is_empty()),
            },
        );
        Ok(())
    }
}
