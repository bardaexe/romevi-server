// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What this server says about itself (`PUBLIC 1`: public facts only, plus its portal id once
//! the license lease named it). The portal runs the server list.
use crate::{Server, app::Hub};
use romevi_session::{
    Error,
    discovery::{self, Info},
};
use std::sync::atomic::Ordering;
impl Hub {
    /// The name players see.
    pub(crate) fn name(&self) -> String {
        self.public_name
            .read()
            .ok()
            .and_then(|name| name.clone())
            .unwrap_or_else(|| "ROME VI dedicated server".into())
    }

    /// The public facts: what `PUBLIC 1` answers, and what the launcher and the portal lease
    /// read.
    pub(crate) fn public_info(&self) -> Result<Info, Error> {
        let players = {
            let lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
            lobby
                .seats
                .values()
                .filter(|seat| seat.left.is_none() && seat.connection != 0)
                .count()
        };
        let accounts = self.accounts.get();
        Ok(Info {
            name: self.name(),
            protocol: romevi_session::VERSION.into(),
            mode: romevi_session::MODE.into(),
            players,
            capacity: self.capacity.load(Ordering::Acquire),
            password: !self.key.is_empty() && !self.account_only.load(Ordering::Acquire),
            sign_in: accounts.is_some(),
            launcher: self.require_launcher.load(Ordering::Acquire),
            public_key: accounts.map(crate::identity::auth::Auth::public_key),
            id: self
                .portal_id
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        })
    }
    /// The portal's id for this server, from its license lease; `None` until it holds one.
    pub(crate) fn set_portal_id(&self, id: Option<String>) {
        let id = id.filter(|id| discovery::portal_id(id));
        if let Some(accounts) = self.accounts.get() {
            accounts.door.set_server(id.clone());
        }
        *self.portal_id.write().unwrap_or_else(|e| e.into_inner()) = id;
    }
}
impl Server {
    /// The server's id on the portal, from its license lease (`portal::Lease::server_id`):
    /// `PUBLIC 1` names it, so the launcher on the same PC shows the server's page. Anything but
    /// a lowercase UUID is dropped.
    pub fn set_portal_id(&self, id: Option<String>) {
        self.shared.set_portal_id(id);
    }

    /// The name players see: at most 64 characters, none of them a control character.
    pub fn set_name(&self, name: &str) -> Result<(), Error> {
        if name.is_empty()
            || name.chars().count() > crate::config::MAX_HOSTNAME
            || name.chars().any(char::is_control)
        {
            return Err(Error::BadFrame);
        }
        *self
            .shared
            .public_name
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(name.to_owned());
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use crate::{Server, ServerOptions};
    use romevi_session::discovery::{self, Info};

    fn public(server: &Server) -> Info {
        let address = server.local_addr().unwrap();
        let trust = romevi_quic::Trust::Key(server.server_key());
        let answer = romevi_link::discovery::exchange(address, trust, "PUBLIC 1").unwrap();
        discovery::decode(answer.strip_prefix("SERVER 1 ").unwrap()).unwrap()
    }

    #[test]
    fn the_public_answer_comes_over_quic_from_the_pinned_key_only() {
        let server = Server::bind_accounts(ServerOptions {
            listen: ([127, 0, 0, 1], 0).into(),
            capacity: 8,
            key: String::new(),
        })
        .unwrap();
        server.serve_in_background();
        let info = public(&server);
        assert!(info.valid());
        assert_eq!(info.protocol, romevi_session::VERSION);
        // On this PC any key is taken (and the one seen is the server's).
        let address = server.local_addr().unwrap();
        assert!(
            romevi_link::discovery::exchange(address, romevi_quic::Trust::Loopback, "PUBLIC 1")
                .unwrap()
                .starts_with("SERVER 1 ")
        );
        // Another key: nothing is asked.
        let other = romevi_quic::Fingerprint::from_bytes([7; 32]);
        assert!(matches!(
            romevi_link::discovery::exchange(address, romevi_quic::Trust::Key(other), "PUBLIC 1"),
            Err(romevi_session::Error::Identity)
        ));
    }

    #[test]
    fn the_public_answer_names_the_portal_id_once_the_lease_gave_one() {
        let server = Server::bind_accounts(ServerOptions {
            listen: ([127, 0, 0, 1], 0).into(),
            capacity: 8,
            key: String::new(),
        })
        .unwrap();
        server.serve_in_background();
        assert_eq!(public(&server).id, None);
        server.set_portal_id(Some("0193b3f2-7c1a-7d2e-9f00-1234567890ab".into()));
        let info = public(&server);
        assert_eq!(
            info.id.as_deref(),
            Some("0193b3f2-7c1a-7d2e-9f00-1234567890ab")
        );
        assert!(info.valid());
        // Not a portal id: left out rather than sent.
        server.set_portal_id(Some("../../etc".into()));
        assert_eq!(public(&server).id, None);
        server.set_portal_id(None);
        assert_eq!(public(&server).id, None);
    }

    #[test]
    fn a_name_is_short_printable_and_counted_in_characters() {
        let server = Server::bind(ServerOptions {
            listen: ([127, 0, 0, 1], 0).into(),
            capacity: 8,
            key: String::new(),
        })
        .unwrap();
        for refused in [String::new(), "a".repeat(65), "two\nlines".to_owned()] {
            assert!(server.set_name(&refused).is_err(), "{refused:?}");
        }
        let long = "é".repeat(64);
        server.set_name(&long).unwrap();
        assert_eq!(server.shared.public_info().unwrap().name, long);
        server.set_name("Community").unwrap();
        assert_eq!(server.shared.public_info().unwrap().name, "Community");
    }
}
