use crate::{Shared, key_matches};
use chacha20poly1305::{ChaCha20Poly1305, Nonce, aead::Aead};
use romevi_session::{Error, PlayerId, Wire};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::Mutex,
    time::{Duration, Instant},
};
const LIFE: Duration = Duration::from_secs(8);
struct Lease {
    profile: Option<u64>,
    expires: Instant,
    bound: Option<PlayerId>,
    banned: bool,
}
#[derive(Default)]
pub(crate) struct Registry(Mutex<BTreeMap<String, Lease>>);
impl Registry {
    pub(super) fn issue(&self, profile: Option<u64>) -> Result<String, Error> {
        let mut leases = self.0.lock().map_err(|_| Error::Launcher)?;
        let now = Instant::now();
        leases.retain(|_, lease| lease.expires > now);
        if leases.len() >= 128 {
            return Err(Error::Launcher);
        }
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| Error::Launcher)?;
        let token = format!("l1.{}", hex(&bytes));
        leases.insert(
            token.clone(),
            Lease {
                profile,
                expires: now + LIFE,
                bound: None,
                banned: false,
            },
        );
        Ok(token)
    }
    pub(crate) fn valid(&self, token: &str, profile: Option<u64>) -> bool {
        self.0.lock().is_ok_and(|leases| {
            leases.get(token).is_some_and(|lease| {
                !lease.banned && lease.expires > Instant::now() && lease.profile == profile
            })
        })
    }
    /// The player the lease's game joined as, once it did.
    fn bound(&self, token: &str) -> Option<PlayerId> {
        self.0.lock().ok()?.get(token)?.bound
    }
    pub(crate) fn bind(&self, token: &str, id: PlayerId) -> Result<(), Error> {
        let mut leases = self.0.lock().map_err(|_| Error::Launcher)?;
        let lease = leases
            .get_mut(token)
            .filter(|lease| {
                !lease.banned && lease.expires > Instant::now() && lease.bound.is_none()
            })
            .ok_or(Error::Launcher)?;
        lease.bound = Some(id);
        Ok(())
    }
    fn ping(&self, token: &str) -> Result<(), Error> {
        let mut leases = self.0.lock().map_err(|_| Error::Launcher)?;
        let lease = leases
            .get_mut(token)
            .filter(|lease| lease.expires > Instant::now())
            .ok_or(Error::Launcher)?;
        if lease.banned {
            return Err(Error::Banned);
        }
        lease.expires = Instant::now() + LIFE;
        Ok(())
    }
    pub(crate) fn revoke_profile(&self, profile: u64) {
        match self.0.lock() {
            Ok(mut leases) => {
                for lease in leases
                    .values_mut()
                    .filter(|lease| lease.profile == Some(profile))
                {
                    lease.banned = true;
                }
            }
            Err(error) => warn!(
                "admin",
                "revoking a banned player's launcher session failed: {error}"
            ),
        }
    }
}
struct Owner<'a> {
    registry: &'a Registry,
    token: String,
}
impl Drop for Owner<'_> {
    fn drop(&mut self) {
        match self.registry.0.lock() {
            Ok(mut leases) => {
                leases.remove(&self.token);
            }
            Err(error) => debug!("player", "cleaning up launcher sessions failed: {error}"),
        }
    }
}
impl Shared {
    pub(super) fn authorize_profile(&self, profile: Option<u64>) -> Result<(), Error> {
        if let Some(profile) = profile {
            if let Some(accounts) = self.accounts.get() {
                if accounts
                    .store()
                    .is_banned(profile)
                    .map_err(|_| Error::Ticket)?
                {
                    return Err(Error::Banned);
                }
            }
        }
        if !self.account_only.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(());
        }
        profile.ok_or(Error::Ticket)?;
        Ok(())
    }
    pub(super) fn serve_launcher(&self, mut wire: Wire, first: &str) -> Result<(), Error> {
        let mut owner: Option<Owner<'_>> = None;
        let mut peer = None;
        let mut sequence = 0u64;
        let mut frame = first.to_owned();
        loop {
            let result = (|| {
                let (client, cipher, request) = self.open_launcher(&frame)?;
                if peer.is_some_and(|previous| previous != client) {
                    return Err(Error::Launcher);
                }
                peer = Some(client);
                let reply = match request.get("op").and_then(Value::as_str) {
                    Some("open") if owner.is_none() => {
                        // Released launchers also send `"role":"guest"`; there is no other role.
                        let ticket = request
                            .get("ticket")
                            .and_then(Value::as_str)
                            .filter(|value| !value.is_empty());
                        let authorized = self.signed_in(ticket).and_then(|signed| {
                            let profile = signed.map(|(id, _, _)| id);
                            self.authorize_profile(profile)?;
                            Ok(profile)
                        });
                        let profile = match authorized {
                            Ok(profile) => profile,
                            Err(Error::Banned) => {
                                return seal(&cipher, &serde_json::json!({"error":"banned"}));
                            }
                            Err(error) => return Err(error),
                        };
                        let supplied = request.get("key").and_then(Value::as_str).unwrap_or("");
                        if profile.is_none()
                            && (self.key.is_empty() || !key_matches(&self.key, supplied))
                        {
                            return Err(Error::Launcher);
                        }
                        let token = self.launchers.issue(profile)?;
                        let reply = serde_json::json!({"lease":token,"ttl_ms":LIFE.as_millis(),"protocol":romevi_session::VERSION.parse::<u32>().unwrap_or(0)});
                        owner = Some(Owner {
                            registry: &self.launchers,
                            token,
                        });
                        reply
                    }
                    Some("ping") => {
                        let next = request
                            .get("sequence")
                            .and_then(Value::as_u64)
                            .filter(|next| *next > sequence)
                            .ok_or(Error::Launcher)?;
                        let current = owner.as_ref().ok_or(Error::Launcher)?;
                        match self.launchers.ping(&current.token) {
                            Ok(()) => {}
                            Err(Error::Banned) => {
                                return seal(&cipher, &serde_json::json!({"error":"banned"}));
                            }
                            Err(error) => return Err(error),
                        }
                        sequence = next;
                        let mut reply =
                            serde_json::json!({"sequence":sequence,"ttl_ms":LIFE.as_millis()});
                        self.lease_news(&current.token, &mut reply);
                        reply
                    }
                    Some("close") if owner.is_some() => {
                        drop(owner.take());
                        serde_json::json!({"closed":true})
                    }
                    _ => return Err(Error::Launcher),
                };
                seal(&cipher, &reply)
            })();
            match result {
                Ok(reply) => wire.write(&reply)?,
                Err(_) => {
                    wire.write("ERROR launcher")?;
                    return Ok(());
                }
            }
            if owner.is_none() {
                return Ok(());
            }
            frame = wire.read()?;
        }
    }
    /// What the launcher shows on the player's Discord (its discord.rs): the player count, the
    /// slots, and the presence the resources set for the lease's player.
    fn lease_news(&self, token: &str, reply: &mut Value) {
        if let Ok(info) = self.public_info() {
            reply["players"] = info.players.into();
            reply["capacity"] = info.capacity.into();
        }
        if let Some(presence) = self
            .launchers
            .bound(token)
            .and_then(|id| self.presence.lock().ok()?.get(&id.get()).cloned())
        {
            reply["presence"] = presence;
        }
    }
    fn open_launcher(&self, frame: &str) -> Result<([u8; 32], ChaCha20Poly1305, Value), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("LAUNCHER") || fields.next() != Some("1") {
            return Err(Error::Launcher);
        }
        let peer = decode(fields.next().ok_or(Error::Launcher)?)?
            .try_into()
            .map_err(|_| Error::Launcher)?;
        let nonce: [u8; 12] = decode(fields.next().ok_or(Error::Launcher)?)?
            .try_into()
            .map_err(|_| Error::Launcher)?;
        let body = decode(fields.next().ok_or(Error::Launcher)?)?;
        if fields.next().is_some() {
            return Err(Error::Launcher);
        }
        let cipher = self
            .accounts
            .get()
            .ok_or(Error::Launcher)?
            .launcher_cipher(peer)?;
        let clear = cipher
            .decrypt(Nonce::from_slice(&nonce), body.as_slice())
            .map_err(|_| Error::Launcher)?;
        if clear.len() > 2048 {
            return Err(Error::Launcher);
        }
        let value = serde_json::from_slice(&clear).map_err(|_| Error::Launcher)?;
        Ok((peer, cipher, value))
    }
}
fn seal(cipher: &ChaCha20Poly1305, reply: &Value) -> Result<String, Error> {
    let mut nonce = [0; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::Launcher)?;
    let body = cipher
        .encrypt(Nonce::from_slice(&nonce), reply.to_string().as_bytes())
        .map_err(|_| Error::Launcher)?;
    Ok(format!("LEASE {} {}", hex(&nonce), hex(&body)))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn decode(text: &str) -> Result<Vec<u8>, Error> {
    if text.len() > 6144 || text.len() % 2 != 0 || !text.is_ascii() {
        return Err(Error::Launcher);
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(|_| Error::Launcher))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::VERSION;
    fn account_server(store: crate::accounts::Store) -> crate::Server {
        let server = crate::Server::bind_accounts(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 2,
            key: String::new(),
        })
        .unwrap();
        server.set_accounts(
            crate::auth::Auth::new(store, crate::auth::portal::testing::keys()).unwrap(),
        );
        server
    }
    #[test]
    fn account_ban_invalidates_its_leases_and_preserves_a_typed_heartbeat_refusal() {
        // Given live leases for two different authenticated accounts.
        let registry = Registry::default();
        let banned = registry.issue(Some(7)).unwrap();
        let other = registry.issue(Some(8)).unwrap();
        // When an administrator bans the first account.
        registry.revoke_profile(7);
        // Then gameplay authorization stops immediately, and only its owner receives a ban refusal.
        assert!(!registry.valid(&banned, Some(7)));
        assert!(matches!(registry.ping(&banned), Err(Error::Banned)));
        assert!(registry.valid(&other, Some(8)));
        assert!(registry.ping(&other).is_ok());
    }
    #[test]
    fn account_access_needs_a_real_profile_and_a_live_lease() {
        let store = crate::accounts::Store::in_memory();
        let profile = store.sign_in("player-account", "player_one", 1).unwrap();
        let expiry = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 60;
        let ticket = store.ticket_key().unwrap().issue(profile.id, expiry);
        let server = account_server(store);
        assert!(matches!(
            server
                .shared
                .join(&format!("JOIN {VERSION} guest testplayer -")),
            Err(Error::Ticket)
        ));
        assert!(matches!(
            server
                .shared
                .join(&format!("JOIN {VERSION} guest testplayer - {ticket}")),
            Err(Error::Launcher)
        ));
        assert!(server.shared.authorize_profile(Some(profile.id)).is_ok());
        assert!(matches!(
            server.shared.authorize_profile(None),
            Err(Error::Ticket)
        ));
        let lease = server.shared.launchers.issue(Some(profile.id)).unwrap();
        let (member, _) = server
            .shared
            .join(&format!(
                "JOIN {VERSION} guest testplayer - {ticket} {lease}"
            ))
            .unwrap();
        drop(member);
        server.shared.launchers.0.lock().unwrap().remove(&lease);
        let replacement = server.shared.launchers.issue(Some(profile.id)).unwrap();
        assert!(
            server
                .shared
                .join(&format!(
                    "JOIN {VERSION} guest testplayer - {ticket} {replacement}"
                ))
                .is_ok()
        );
    }
    #[test]
    fn every_player_joins_alike_and_no_one_hosts() {
        let store = crate::accounts::Store::in_memory();
        let first = store.sign_in("first-account", "first_player", 1).unwrap();
        let second = store.sign_in("second-account", "second_player", 1).unwrap();
        let expiry = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 60;
        let tickets = [
            store.ticket_key().unwrap().issue(first.id, expiry),
            store.ticket_key().unwrap().issue(second.id, expiry),
        ];
        let server = account_server(store);
        let first_lease = server.shared.launchers.issue(Some(first.id)).unwrap();
        assert!(matches!(
            server.shared.join(&format!(
                "JOIN {VERSION} host first_player - {} {first_lease}",
                tickets[0]
            )),
            Err(Error::BadFrame)
        ));
        let (_first, _) = server
            .shared
            .join(&format!(
                "JOIN {VERSION} guest first_player - {} {first_lease}",
                tickets[0]
            ))
            .unwrap();
        let second_lease = server.shared.launchers.issue(Some(second.id)).unwrap();
        assert!(
            server
                .shared
                .join(&format!(
                    "JOIN {VERSION} guest second_player - {} {second_lease}",
                    tickets[1]
                ))
                .is_ok()
        );
    }
    #[test]
    fn a_ping_tells_the_launcher_the_count_and_its_players_presence() {
        let server = account_server(crate::accounts::Store::in_memory());
        let token = server.shared.launchers.issue(Some(7)).unwrap();
        let presence = serde_json::json!({ "state": "Downtown" });
        server
            .shared
            .presence
            .lock()
            .unwrap()
            .insert(4, presence.clone());
        // Before its game joined: the count only.
        let mut reply = serde_json::json!({ "sequence": 1 });
        server.shared.lease_news(&token, &mut reply);
        assert_eq!(
            reply,
            serde_json::json!({ "sequence": 1, "players": 0, "capacity": 2 })
        );
        // Joined as player 4: its presence too, and no one else's.
        server
            .shared
            .launchers
            .bind(&token, PlayerId::new(4))
            .unwrap();
        server.shared.lease_news(&token, &mut reply);
        assert_eq!(reply["presence"], presence);
        let other = server.shared.launchers.issue(Some(8)).unwrap();
        server
            .shared
            .launchers
            .bind(&other, PlayerId::new(5))
            .unwrap();
        let mut reply = serde_json::json!({});
        server.shared.lease_news(&other, &mut reply);
        assert!(reply.get("presence").is_none());
    }
    #[test]
    fn lease_is_bound_to_its_profile() {
        let registry = Registry::default();
        let token = registry.issue(Some(7)).unwrap();
        assert!(registry.valid(&token, Some(7)));
        assert!(!registry.valid(&token, Some(8)));
    }
    #[test]
    fn closed_launcher_revokes_its_lease() {
        let registry = Registry::default();
        let token = registry.issue(None).unwrap();
        let owner = Owner {
            registry: &registry,
            token: token.clone(),
        };
        drop(owner);
        assert!(!registry.valid(&token, None));
    }
    #[test]
    fn expired_lease_cannot_be_renewed() {
        let registry = Registry::default();
        let token = registry.issue(None).unwrap();
        registry.0.lock().unwrap().get_mut(&token).unwrap().expires =
            Instant::now() - Duration::from_secs(1);
        assert!(!registry.valid(&token, None));
        assert!(registry.ping(&token).is_err());
    }
}
