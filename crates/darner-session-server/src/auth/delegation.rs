//! Short-lived grants are bound to a destination server's X25519 identity.
//! Community hosts receive a grant, never the Discord bearer token.
use std::{collections::BTreeMap,net::SocketAddr,time::{Duration,Instant}};
use super::{Auth,DiscordUser,cipher,hex,unhex,now,INFO};
use anyhow::{Context,bail};
use chacha20poly1305::{aead::{Aead,KeyInit},ChaCha20Poly1305,Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey,StaticSecret};
use serde_json::Value;
pub(super) struct Broker{address:SocketAddr,key:[u8;32]}
struct Grant{audience:[u8;32],user:DiscordUser,until:Instant}
#[derive(Default)]pub(super) struct Grants(BTreeMap<String,Grant>);
impl Auth{
    pub fn set_identity_broker(&self,address:SocketAddr,key:&str)->anyhow::Result<()>{let key=unhex(key).and_then(|bytes|bytes.try_into().ok()).context("invalid identity broker key")?;self.broker.set(Broker{address,key}).map_err(|_|anyhow::anyhow!("identity broker already configured"))}
    pub(super) fn resolve_grant(&self,token:&str)->anyhow::Result<DiscordUser>{
        let broker=self.broker.get().context("this server has no trusted identity broker")?;
        let cipher=client_cipher(&self.secret,&PublicKey::from(broker.key))?;
        let line=envelope("REDEEM",&self.public_key(),&cipher,&serde_json::json!({"grant":token}))?;
        let answer=darner_session::discovery::exchange(broker.address,&line)?;
        let value=reply(&answer,"IDENTITY",&cipher)?;
        let id=value.get("id").and_then(Value::as_u64).filter(|id|*id!=0).context("invalid delegated profile")?;
        let name=value.get("name").and_then(Value::as_str).filter(|name|!name.is_empty()&&name.chars().count()<=100&&!name.chars().any(char::is_control)).context("invalid delegated name")?;
        Ok(DiscordUser{id,name:name.into()})
    }
    pub fn delegation_answer(&self,frame:&str)->String{self.delegation_inner(frame).unwrap_or_else(|_|"ERROR identity".into())}
    fn delegation_inner(&self,frame:&str)->anyhow::Result<String>{
        let fields=frame.split_whitespace().collect::<Vec<_>>();let [operation,"1",peer,nonce,body]=fields.as_slice()else{bail!("invalid identity frame");};
        let peer:[u8;32]=unhex(peer).and_then(|bytes|bytes.try_into().ok()).context("invalid identity peer")?;
        let nonce:[u8;12]=unhex(nonce).and_then(|bytes|bytes.try_into().ok()).context("invalid identity nonce")?;
        let body=unhex(body).context("invalid identity body")?;let cipher=cipher(&self.secret,&PublicKey::from(peer));
        let clear=cipher.decrypt(Nonce::from_slice(&nonce),body.as_slice()).map_err(|_|anyhow::anyhow!("invalid identity proof"))?;
        let value:Value=serde_json::from_slice(&clear)?;
        let (tag,value)=match *operation{
            "GRANT"=>{
                let ticket=value.get("ticket").and_then(Value::as_str).context("ticket required")?;
                let audience=value.get("audience").and_then(Value::as_str).and_then(unhex).and_then(|bytes|bytes.try_into().ok()).context("destination identity required")?;
                let id=self.store.ticket_key()?.check(ticket,now()).map_err(|_|anyhow::anyhow!("invalid broker ticket"))?;
                let profile=self.store.profile(id)?.context("profile missing")?;
                if self.store.is_banned(id)?{bail!("account is banned");}
                let mut grants=self.grants.lock().map_err(|_|anyhow::anyhow!("identity registry unavailable"))?;let now=Instant::now();grants.0.retain(|_,grant|grant.until>now);
                if grants.0.len()>=1024{bail!("identity registry full");}
                let mut random=[0;32];getrandom::fill(&mut random).map_err(|_|anyhow::anyhow!("random source unavailable"))?;let token=format!("g1.{}",hex(&random));
                grants.0.insert(token.clone(),Grant{audience,user:DiscordUser{id,name:profile.name},until:now+Duration::from_secs(60)});
                ("GRANT",serde_json::json!({"grant":token,"expires_in":60}))
            },
            "REDEEM"=>{
                let token=value.get("grant").and_then(Value::as_str).context("grant required")?;
                let grants=self.grants.lock().map_err(|_|anyhow::anyhow!("identity registry unavailable"))?;
                let grant=grants.0.get(token).filter(|grant|grant.until>Instant::now()&&grant.audience==peer).context("grant expired or destination mismatch")?;
                if self.store.is_banned(grant.user.id)?{bail!("account is banned");}
                ("IDENTITY",serde_json::json!({"id":grant.user.id,"name":grant.user.name}))
            },
            _=>bail!("unknown identity operation"),
        };
        let mut nonce=[0;12];getrandom::fill(&mut nonce).map_err(|_|anyhow::anyhow!("random source unavailable"))?;
        let sealed=cipher.encrypt(Nonce::from_slice(&nonce),value.to_string().as_bytes()).map_err(|_|anyhow::anyhow!("identity encryption failed"))?;
        Ok(format!("{tag} {} {}",hex(&nonce),hex(&sealed)))
    }
}
fn client_cipher(secret:&StaticSecret,server:&PublicKey)->anyhow::Result<ChaCha20Poly1305>{let mut salt=PublicKey::from(secret).as_bytes().to_vec();salt.extend_from_slice(server.as_bytes());let mut key=[0;32];Hkdf::<Sha256>::new(Some(&salt),secret.diffie_hellman(server).as_bytes()).expand(INFO,&mut key).map_err(|_|anyhow::anyhow!("identity key derivation failed"))?;Ok(ChaCha20Poly1305::new(&key.into()))}
fn envelope(operation:&str,peer:&str,cipher:&ChaCha20Poly1305,value:&Value)->anyhow::Result<String>{let mut nonce=[0;12];getrandom::fill(&mut nonce).map_err(|_|anyhow::anyhow!("random source unavailable"))?;let sealed=cipher.encrypt(Nonce::from_slice(&nonce),value.to_string().as_bytes()).map_err(|_|anyhow::anyhow!("identity encryption failed"))?;Ok(format!("{operation} 1 {peer} {} {}",hex(&nonce),hex(&sealed)))}
fn reply(answer:&str,operation:&str,cipher:&ChaCha20Poly1305)->anyhow::Result<Value>{let fields=answer.split_whitespace().collect::<Vec<_>>();let [tag,nonce,body]=fields.as_slice()else{bail!("invalid identity response");};if *tag!=operation{bail!("identity refused");}let nonce:[u8;12]=unhex(nonce).and_then(|bytes|bytes.try_into().ok()).context("invalid identity nonce")?;let body=unhex(body).context("invalid identity body")?;let clear=cipher.decrypt(Nonce::from_slice(&nonce),body.as_slice()).map_err(|_|anyhow::anyhow!("invalid identity proof"))?;Ok(serde_json::from_slice(&clear)?)}
#[cfg(test)]mod tests{
    use super::*;
    #[test]
    fn account_ban_invalidates_existing_identity_grants_and_ticket_replays(){
        // Given a ticket and a grant already encrypted for the intended game server.
        let auth=Auth::local_accounts(crate::accounts::Store::in_memory()).unwrap();
        auth.store.sign_in(77,"Test player",now()).unwrap();auth.store.sign_in(88,"Test owner",now()).unwrap();
        let ticket=auth.store.ticket_key().unwrap().issue(77,now()+60);
        let destination=StaticSecret::from([5;32]);let launcher=StaticSecret::from([6;32]);
        let server=PublicKey::from(<[u8;32]>::try_from(unhex(&auth.public_key()).unwrap()).unwrap());
        let launcher_box=client_cipher(&launcher,&server).unwrap();
        let request=envelope("GRANT",&hex(PublicKey::from(&launcher).as_bytes()),&launcher_box,&serde_json::json!({"ticket":ticket,"audience":hex(PublicKey::from(&destination).as_bytes())})).unwrap();
        let answer=auth.delegation_answer(&request);let grant=reply(&answer,"GRANT",&launcher_box).unwrap()["grant"].as_str().unwrap().to_owned();
        let destination_box=client_cipher(&destination,&server).unwrap();
        let redeem=envelope("REDEEM",&hex(PublicKey::from(&destination).as_bytes()),&destination_box,&serde_json::json!({"grant":grant})).unwrap();
        // When the account is banned before redemption.
        auth.store.ban_account(77,88,&crate::accounts::moderation::Reason::parse("Test broker ban").unwrap(),now()).unwrap();
        // Then the already-issued grant and replayed valid ticket are both refused.
        assert_eq!(auth.delegation_answer(&redeem),"ERROR identity");
        assert_eq!(auth.delegation_answer(&request),"ERROR identity");
    }
    #[test]fn grants_cannot_be_redeemed_by_another_server_or_after_expiry(){
        let path=std::env::temp_dir().join(format!("leonida-grants-{}.redb",std::process::id()));let store=crate::accounts::Store::open(&path,crate::names::Rules::default()).unwrap();let auth=Auth::new(store,|_|bail!("Discord must not be used by this test")).unwrap();let profile=auth.store.sign_in(77,"Test player",now()).unwrap();let ticket=auth.store.ticket_key().unwrap().issue(profile.id,now()+60);
        let destination=StaticSecret::from([5;32]);let other=StaticSecret::from([6;32]);let server=PublicKey::from(<[u8;32]>::try_from(unhex(&auth.public_key()).unwrap()).unwrap());let box1=client_cipher(&other,&server).unwrap();
        let request=envelope("GRANT",&hex(PublicKey::from(&other).as_bytes()),&box1,&serde_json::json!({"ticket":ticket,"audience":hex(PublicKey::from(&destination).as_bytes())})).unwrap();let answer=auth.delegation_answer(&request);let grant=reply(&answer,"GRANT",&box1).unwrap()["grant"].as_str().unwrap().to_owned();
        let wrong=envelope("REDEEM",&hex(PublicKey::from(&other).as_bytes()),&box1,&serde_json::json!({"grant":grant})).unwrap();assert_eq!(auth.delegation_answer(&wrong),"ERROR identity");
        let box2=client_cipher(&destination,&server).unwrap();let correct=envelope("REDEEM",&hex(PublicKey::from(&destination).as_bytes()),&box2,&serde_json::json!({"grant":grant})).unwrap();assert_eq!(reply(&auth.delegation_answer(&correct),"IDENTITY",&box2).unwrap()["id"],77);
        auth.grants.lock().unwrap().0.get_mut(&grant).unwrap().until=Instant::now();assert_eq!(auth.delegation_answer(&correct),"ERROR identity");drop(auth);std::fs::remove_file(path).unwrap();
    }
}
