use std::{collections::BTreeMap,sync::Mutex,time::{Duration,Instant}};
use chacha20poly1305::{aead::Aead,ChaCha20Poly1305,Nonce};
use romevi_session::{Error,PlayerId,Role,Wire};
use serde_json::Value;
use crate::{Shared,key_matches};
const LIFE:Duration=Duration::from_secs(8);
struct Lease {role:Role,profile:Option<u64>,expires:Instant,bound:Option<PlayerId>,banned:bool}
#[derive(Default)]
pub(crate) struct Registry(Mutex<BTreeMap<String,Lease>>);
impl Registry {
    pub(super) fn issue(&self,role:Role,profile:Option<u64>)->Result<String,Error> {
        let mut leases=self.0.lock().map_err(|_|Error::Launcher)?;
        let now=Instant::now();leases.retain(|_,lease|lease.expires>now);
        if leases.len()>=128{return Err(Error::Launcher);}
        let mut bytes=[0;32];getrandom::fill(&mut bytes).map_err(|_|Error::Launcher)?;
        let token=format!("l1.{}",hex(&bytes));
        leases.insert(token.clone(),Lease{role,profile,expires:now+LIFE,bound:None,banned:false});Ok(token)
    }
    pub(crate) fn valid(&self,token:&str,role:Role,profile:Option<u64>)->bool {
        self.0.lock().is_ok_and(|leases|leases.get(token).is_some_and(|lease|!lease.banned && lease.expires>Instant::now() && lease.role==role && lease.profile==profile))
    }
    pub(crate) fn bind(&self,token:&str,id:PlayerId)->Result<(),Error> {
        let mut leases=self.0.lock().map_err(|_|Error::Launcher)?;
        let lease=leases.get_mut(token).filter(|lease|!lease.banned && lease.expires>Instant::now() && lease.bound.is_none()).ok_or(Error::Launcher)?;
        lease.bound=Some(id);Ok(())
    }
    fn ping(&self,token:&str)->Result<(),Error> {
        let mut leases=self.0.lock().map_err(|_|Error::Launcher)?;
        let lease=leases.get_mut(token).filter(|lease|lease.expires>Instant::now()).ok_or(Error::Launcher)?;
        if lease.banned{return Err(Error::Banned);}
        lease.expires=Instant::now()+LIFE;Ok(())
    }
    pub(crate) fn revoke_profile(&self,profile:u64){
        match self.0.lock(){
            Ok(mut leases)=>for lease in leases.values_mut().filter(|lease|lease.profile==Some(profile)){lease.banned=true;},
            Err(error)=>eprintln!("Launcher moderation revocation failed: {error}"),
        }
    }
}
struct Owner<'a>{registry:&'a Registry,token:String}
impl Drop for Owner<'_>{fn drop(&mut self){match self.registry.0.lock(){Ok(mut leases)=>{leases.remove(&self.token);},Err(error)=>eprintln!("Launcher lease cleanup failed: {error}"),}}}
impl Shared {
    pub(super) fn authorize_profile(&self,role:Role,profile:Option<u64>)->Result<(),Error>{
        if let Some(profile)=profile {
            if let Some(accounts)=self.accounts.get(){
                if accounts.store().is_banned(profile).map_err(|_|Error::Ticket)?{return Err(Error::Banned);}
            }
        }
        if !self.account_only.load(std::sync::atomic::Ordering::Acquire){return Ok(());}
        let profile=profile.ok_or(Error::Ticket)?;
        if role==Role::Host&&(self.mode!=romevi_session::Mode::Story||!self.story_hosts.get().is_some_and(|hosts|hosts.is_empty()||hosts.contains(&profile))){return Err(Error::Launcher);}
        Ok(())
    }
    pub(super) fn serve_launcher(&self,mut wire:Wire,first:&str)->Result<(),Error> {
        let mut owner:Option<Owner<'_>>=None;
        let mut peer=None;let mut sequence=0u64;let mut frame=first.to_owned();
        loop {
            let result=(|| {
                let (client,cipher,request)=self.open_launcher(&frame)?;
                if peer.is_some_and(|previous|previous!=client){return Err(Error::Launcher);}
                peer=Some(client);
                let reply=match request.get("op").and_then(Value::as_str) {
                    Some("open") if owner.is_none()=>{
                        let role=request.get("role").and_then(Value::as_str).ok_or(Error::Launcher)?.parse::<Role>()?;
                        let ticket=request.get("ticket").and_then(Value::as_str).filter(|value|!value.is_empty());
                        let authorized=self.signed_in(ticket).and_then(|signed|{let profile=signed.map(|(id,_)|id);self.authorize_profile(role,profile)?;Ok(profile)});
                        let profile=match authorized{
                            Ok(profile)=>profile,
                            Err(Error::Banned)=>return seal(&cipher,&serde_json::json!({"error":"banned"})),
                            Err(error)=>return Err(error),
                        };
                        let supplied=request.get("key").and_then(Value::as_str).unwrap_or("");
                        let expected=match role{Role::Host=>&self.host_key,Role::Guest=>&self.guest_key};
                        if profile.is_none() && (expected.is_empty() || !key_matches(expected,supplied)){return Err(Error::Launcher);}
                        let token=self.launchers.issue(role,profile)?;
                        let reply=serde_json::json!({"lease":token,"ttl_ms":LIFE.as_millis(),"protocol":10});
                        owner=Some(Owner{registry:&self.launchers,token});reply
                    },
                    Some("ping")=>{
                        let next=request.get("sequence").and_then(Value::as_u64).filter(|next|*next>sequence).ok_or(Error::Launcher)?;
                        let current=owner.as_ref().ok_or(Error::Launcher)?;
                        match self.launchers.ping(&current.token){
                            Ok(())=>{},
                            Err(Error::Banned)=>return seal(&cipher,&serde_json::json!({"error":"banned"})),
                            Err(error)=>return Err(error),
                        }
                        sequence=next;
                        serde_json::json!({"sequence":sequence,"ttl_ms":LIFE.as_millis()})
                    },
                    Some("close") if owner.is_some()=>{drop(owner.take());serde_json::json!({"closed":true})},
                    _=>return Err(Error::Launcher),
                };
                seal(&cipher,&reply)
            })();
            match result{Ok(reply)=>wire.write(&reply)?,Err(_)=>{wire.write("ERROR launcher")?;return Ok(());}}
            if owner.is_none(){return Ok(());}
            frame=wire.read()?;
        }
    }
    fn open_launcher(&self,frame:&str)->Result<([u8;32],ChaCha20Poly1305,Value),Error> {
        let mut fields=frame.split_whitespace();
        if fields.next()!=Some("LAUNCHER") || fields.next()!=Some("1"){return Err(Error::Launcher);}
        let peer=decode(fields.next().ok_or(Error::Launcher)?)?.try_into().map_err(|_|Error::Launcher)?;
        let nonce:[u8;12]=decode(fields.next().ok_or(Error::Launcher)?)?.try_into().map_err(|_|Error::Launcher)?;
        let body=decode(fields.next().ok_or(Error::Launcher)?)?;
        if fields.next().is_some(){return Err(Error::Launcher);}
        let cipher=self.accounts.get().ok_or(Error::Launcher)?.launcher_cipher(peer)?;
        let clear=cipher.decrypt(Nonce::from_slice(&nonce),body.as_slice()).map_err(|_|Error::Launcher)?;
        if clear.len()>2048{return Err(Error::Launcher);}
        let value=serde_json::from_slice(&clear).map_err(|_|Error::Launcher)?;
        Ok((peer,cipher,value))
    }
}
fn seal(cipher:&ChaCha20Poly1305,reply:&Value)->Result<String,Error>{
    let mut nonce=[0;12];getrandom::fill(&mut nonce).map_err(|_|Error::Launcher)?;
    let body=cipher.encrypt(Nonce::from_slice(&nonce),reply.to_string().as_bytes()).map_err(|_|Error::Launcher)?;
    Ok(format!("LEASE {} {}",hex(&nonce),hex(&body)))
}
fn hex(bytes:&[u8])->String{bytes.iter().map(|byte|format!("{byte:02x}")).collect()}
fn decode(text:&str)->Result<Vec<u8>,Error>{
    if text.len()>6144 || text.len()%2!=0 || !text.is_ascii(){return Err(Error::Launcher);}
    (0..text.len()).step_by(2).map(|i|u8::from_str_radix(&text[i..i+2],16).map_err(|_|Error::Launcher)).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_ban_invalidates_its_leases_and_preserves_a_typed_heartbeat_refusal(){
        // Given live leases for two different authenticated accounts.
        let registry=Registry::default();let banned=registry.issue(Role::Guest,Some(7)).unwrap();let other=registry.issue(Role::Guest,Some(8)).unwrap();
        // When an administrator bans the first account.
        registry.revoke_profile(7);
        // Then gameplay authorization stops immediately, and only its owner receives a ban refusal.
        assert!(!registry.valid(&banned,Role::Guest,Some(7)));
        assert!(matches!(registry.ping(&banned),Err(Error::Banned)));
        assert!(registry.valid(&other,Role::Guest,Some(8)));assert!(registry.ping(&other).is_ok());
    }
    #[test]
    fn account_access_needs_a_real_profile_live_lease_and_host_allowlist(){
        let store=crate::accounts::Store::in_memory();let profile=store.sign_in("player-account","player_one",1).unwrap();let expiry=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()+60;let ticket=store.ticket_key().unwrap().issue(profile.id,expiry);
        let server=crate::Server::bind_accounts(crate::ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:romevi_session::Mode::Story,capacity:2,host_key:"old-host-key-123456".into(),guest_key:"old-guest-key-123456".into(),missions:crate::MissionTable::default()},&[profile.id]).unwrap();server.set_accounts(crate::auth::Auth::new(store,crate::auth::portal::testing::keys()).unwrap());
        assert!(matches!(server.shared.join("JOIN 10 guest testplayer -"),Err(Error::Ticket)));
        assert!(matches!(server.shared.join(&format!("JOIN 10 guest testplayer - {ticket}")),Err(Error::Launcher)));
        assert!(server.shared.authorize_profile(Role::Host,Some(profile.id)).is_ok());assert!(server.shared.authorize_profile(Role::Host,Some(profile.id+1)).is_err());
        let lease=server.shared.launchers.issue(Role::Guest,Some(profile.id)).unwrap();let (member,_)=server.shared.join(&format!("JOIN 10 guest testplayer - {ticket} {lease}")).unwrap();assert_eq!(member.role,Role::Guest);drop(member);
        server.shared.launchers.0.lock().unwrap().remove(&lease);let replacement=server.shared.launchers.issue(Role::Guest,Some(profile.id)).unwrap();assert!(server.shared.join(&format!("JOIN 10 guest testplayer - {ticket} {replacement}")).is_ok());
    }
    #[test]
    fn any_verified_account_can_host_but_cannot_replace_an_occupied_host(){
        let store=crate::accounts::Store::in_memory();
        let first=store.sign_in("first-account","first_player",1).unwrap();
        let second=store.sign_in("second-account","second_player",1).unwrap();
        let expiry=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()+60;
        let tickets=[store.ticket_key().unwrap().issue(first.id,expiry),store.ticket_key().unwrap().issue(second.id,expiry)];
        let server=crate::Server::bind_accounts(crate::ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:romevi_session::Mode::Story,capacity:2,host_key:String::new(),guest_key:String::new(),missions:crate::MissionTable::default()},&[]).unwrap();
        server.set_accounts(crate::auth::Auth::new(store,crate::auth::portal::testing::keys()).unwrap());
        assert!(matches!(server.shared.join("JOIN 10 host first_player -"),Err(Error::Ticket)));
        assert!(matches!(server.shared.join(&format!("JOIN 10 host first_player - {}",tickets[0])),Err(Error::Launcher)));
        let first_lease=server.shared.launchers.issue(Role::Host,Some(first.id)).unwrap();
        let (_host,_)=server.shared.join(&format!("JOIN 10 host first_player - {} {first_lease}",tickets[0])).unwrap();
        let second_lease=server.shared.launchers.issue(Role::Host,Some(second.id)).unwrap();
        assert!(matches!(server.shared.join(&format!("JOIN 10 host second_player - {} {second_lease}",tickets[1])),Err(Error::HostPresent)));
        let guest_lease=server.shared.launchers.issue(Role::Guest,Some(second.id)).unwrap();
        assert!(server.shared.join(&format!("JOIN 10 guest second_player - {} {guest_lease}",tickets[1])).is_ok());
    }
    #[test]
    fn roleplay_never_accepts_a_player_host_even_with_an_empty_allowlist(){
        let server=crate::Server::bind_accounts(crate::ServerOptions{listen:"127.0.0.1:0".parse().unwrap(),mode:romevi_session::Mode::FreeRoam,capacity:2,host_key:String::new(),guest_key:String::new(),missions:crate::MissionTable::default()},&[]).unwrap();
        assert!(matches!(server.shared.authorize_profile(Role::Host,Some(123)),Err(Error::Launcher)));
        assert!(server.shared.authorize_profile(Role::Guest,Some(123)).is_ok());
    }
    #[test]
    fn lease_is_bound_to_role_and_profile(){let registry=Registry::default();let token=registry.issue(Role::Guest,Some(7)).unwrap();assert!(registry.valid(&token,Role::Guest,Some(7)));assert!(!registry.valid(&token,Role::Host,Some(7)));assert!(!registry.valid(&token,Role::Guest,Some(8)));}
    #[test]
    fn closed_launcher_revokes_its_lease(){let registry=Registry::default();let token=registry.issue(Role::Guest,None).unwrap();let owner=Owner{registry:&registry,token:token.clone()};drop(owner);assert!(!registry.valid(&token,Role::Guest,None));}
    #[test]
    fn expired_lease_cannot_be_renewed(){let registry=Registry::default();let token=registry.issue(Role::Guest,None).unwrap();registry.0.lock().unwrap().get_mut(&token).unwrap().expires=Instant::now()-Duration::from_secs(1);assert!(!registry.valid(&token,Role::Guest,None));assert!(registry.ping(&token).is_err());}
}
