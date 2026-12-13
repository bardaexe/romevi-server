//! What this server says about itself (`PUBLIC 1`: public facts only, plus its portal id once
//! the license lease named it), and its registration with a directory
//! (`directory_endpoint`): the server announces its game port, and the directory checks it by
//! asking that port.
use crate::{Server, Shared};
use romevi_session::{
    Error,
    discovery::{self, Info},
};
use std::{
    net::SocketAddr,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
const HEARTBEAT: Duration = Duration::from_secs(25);
impl Shared {
    /// The name players see.
    pub(crate) fn name(&self) -> String {
        self.public_name
            .read()
            .ok()
            .and_then(|name| name.clone())
            .unwrap_or_else(|| "ROME VI dedicated server".into())
    }
    pub(super) fn public_info(&self) -> Result<Info, Error> {
        let lobby = self.lobby.lock().map_err(|_| Error::BadFrame)?;
        let players = lobby
            .seats
            .values()
            .filter(|seat| seat.left.is_none() && seat.connection != 0)
            .count();
        Ok(Info {
            name: self.name(),
            protocol: romevi_session::VERSION.into(),
            mode: romevi_session::MODE.into(),
            players,
            capacity: self.capacity.load(Ordering::Acquire),
            password: !self.account_only.load(Ordering::Acquire) && !self.key.is_empty(),
            sign_in: self.accounts.get().is_some(),
            launcher: self.require_launcher.load(Ordering::Acquire),
            public_key: self.accounts.get().map(|accounts| accounts.public_key()),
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
    pub fn set_name(&self, name: &str) -> Result<(), Error> {
        if name.is_empty() || name.chars().count() > 64 || name.chars().any(char::is_control) {
            return Err(Error::BadFrame);
        }
        let mut slot = self
            .shared
            .public_name
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *slot = Some(name.into());
        Ok(())
    }
    /// Registration runs until this server is dropped, without blocking players.
    pub fn advertise(&self, directory: SocketAddr, public_port: u16) -> std::io::Result<()> {
        if public_port < 1024 {
            return Err(std::io::Error::other(
                "public game port must be 1024 or higher",
            ));
        }
        let weak = Arc::downgrade(&self.shared);
        thread::Builder::new()
            .name("romevi-directory-heartbeat".into())
            .spawn(move || {
                // run() starts accepting immediately after configuration completes.
                let mut next = Instant::now() + Duration::from_secs(1);
                loop {
                    if weak.strong_count() == 0 {
                        break;
                    }
                    if Instant::now() >= next {
                        match discovery::exchange(directory, &format!("ANNOUNCE 1 {public_port}")) {
                            Ok(reply) if reply == "ANNOUNCED 1 90" => {}
                            Ok(_) => {
                                warn!("server", "the directory refused this server's registration")
                            }
                            Err(error) => {
                                warn!("server", "the directory is unreachable: {}", error.code())
                            }
                        }
                        next = Instant::now() + HEARTBEAT;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            })?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use crate::{Server, ServerOptions};
    use romevi_session::discovery::{self, Info};

    fn public(server: &Server) -> Info {
        let address = server.local_addr().unwrap();
        let shared = server.shared.clone();
        let listener = server.listener.try_clone().unwrap();
        std::thread::spawn(move || {
            if let Ok((socket, _)) = listener.accept() {
                let _ = shared.serve(socket);
            }
        });
        let answer = discovery::exchange(address, "PUBLIC 1").unwrap();
        discovery::decode(answer.strip_prefix("SERVER 1 ").unwrap()).unwrap()
    }

    #[test]
    fn the_public_answer_names_the_portal_id_once_the_lease_gave_one() {
        let server = Server::bind_accounts(ServerOptions {
            listen: ([127, 0, 0, 1], 0).into(),
            capacity: 8,
            key: String::new(),
        })
        .unwrap();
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
}
