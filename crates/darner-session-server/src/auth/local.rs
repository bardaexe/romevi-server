use std::{collections::BTreeMap,net::IpAddr,sync::{Mutex,atomic::{AtomicUsize,Ordering}},time::{Duration,Instant}};
use argon2::{Argon2,Algorithm,Version,Params,password_hash::{PasswordHash,PasswordHasher,PasswordVerifier,SaltString}};
use chacha20poly1305::{aead::Aead,Nonce};
use serde_json::Value;
use zeroize::Zeroizing;
use super::{Auth,cipher,hex,unhex,now};
use x25519_dalek::PublicKey;
pub(super) struct Login{dummy:String,active:AtomicUsize,rates:Mutex<BTreeMap<IpAddr,(Instant,u8)>>}
impl Login{
    pub fn new()->anyhow::Result<Self>{Ok(Self{dummy:hash("unused-account-timing-sample")?,active:AtomicUsize::new(0),rates:Mutex::default()})}
    fn admit(&self,peer:IpAddr)->Result<Slot<'_>,&'static str>{
        let now=Instant::now();let mut rates=self.rates.lock().map_err(|_|"server")?;rates.retain(|_,(since,_)|now.saturating_duration_since(*since)<Duration::from_secs(60));
        if rates.len()>=1024&&!rates.contains_key(&peer){return Err("rate");}let entry=rates.entry(peer).or_insert((now,0));if entry.1>=20{return Err("rate");}entry.1=entry.1.saturating_add(1);drop(rates);
        if self.active.fetch_add(1,Ordering::AcqRel)>=4{self.active.fetch_sub(1,Ordering::AcqRel);return Err("busy");}Ok(Slot(self))
    }
}
struct Slot<'a>(&'a Login);impl Drop for Slot<'_>{fn drop(&mut self){self.0.active.fetch_sub(1,Ordering::AcqRel);}}
fn argon()->anyhow::Result<Argon2<'static>>{let params=Params::new(65536,3,1,Some(32)).map_err(|_|anyhow::anyhow!("invalid password parameters"))?;Ok(Argon2::new(Algorithm::Argon2id,Version::V0x13,params))}
fn hash(password:&str)->anyhow::Result<String>{let mut random=[0;16];getrandom::fill(&mut random).map_err(|_|anyhow::anyhow!("random source unavailable"))?;let salt=SaltString::encode_b64(&random).map_err(|_|anyhow::anyhow!("invalid salt"))?;argon()?.hash_password(password.as_bytes(),&salt).map(|hash|hash.to_string()).map_err(|_|anyhow::anyhow!("password hashing failed"))}
fn verifies(password:&str,phc:&str)->bool{let Ok(hash)=PasswordHash::new(phc)else{return false;};argon().is_ok_and(|argon|argon.verify_password(password.as_bytes(),&hash).is_ok())}
impl Auth{
    pub fn account_answer(&self,frame:&str,peer:IpAddr)->String{self.account_envelope(frame,peer).unwrap_or_else(|_|"ERROR account".into())}
    fn account_envelope(&self,frame:&str,peer:IpAddr)->anyhow::Result<String>{
        let fields=frame.split_whitespace().collect::<Vec<_>>();let ["ACCOUNT","1",client,nonce,body]=fields.as_slice()else{anyhow::bail!("invalid account frame");};
        let client:[u8;32]=unhex(client).and_then(|bytes|bytes.try_into().ok()).ok_or_else(||anyhow::anyhow!("invalid account peer"))?;let nonce:[u8;12]=unhex(nonce).and_then(|bytes|bytes.try_into().ok()).ok_or_else(||anyhow::anyhow!("invalid nonce"))?;let body=unhex(body).ok_or_else(||anyhow::anyhow!("invalid body"))?;
        let cipher=cipher(&self.secret,&PublicKey::from(client));let clear=Zeroizing::new(cipher.decrypt(Nonce::from_slice(&nonce),body.as_slice()).map_err(|_|anyhow::anyhow!("invalid account proof"))?);
        let mut value:Value=serde_json::from_slice(&clear)?;
        let password=Zeroizing::new(match value.get_mut("password").map(Value::take){Some(Value::String(password))=>password,_=>String::new()});
        let result=if self.broker.get().is_some(){Err("authority")}else{self.local.admit(peer).and_then(|_slot|self.account_operation(&value,&password))};
        let reply=match result{Ok(reply)=>reply,Err(reason)=>serde_json::json!({"error":reason})};
        let mut nonce=[0;12];getrandom::fill(&mut nonce).map_err(|_|anyhow::anyhow!("random source unavailable"))?;let sealed=cipher.encrypt(Nonce::from_slice(&nonce),reply.to_string().as_bytes()).map_err(|_|anyhow::anyhow!("account reply encryption failed"))?;
        Ok(format!("ACCOUNT {} {}",hex(&nonce),hex(&sealed)))
    }
    fn account_operation(&self,request:&Value,password:&str)->Result<Value,&'static str>{
        let operation=request.get("op").and_then(Value::as_str).ok_or("frame")?;
        if operation=="logout"{let refresh=request.get("refresh").and_then(Value::as_str).ok_or("credentials")?;self.store.revoke_session(refresh).map_err(|_|"server")?;return Ok(serde_json::json!({"signed_out":true}));}
        let timestamp=now();
        let session=if operation=="refresh"{let refresh=request.get("refresh").and_then(Value::as_str).ok_or("credentials")?;self.store.rotate_session(Some(refresh),None,timestamp).map_err(|_|"server")?.ok_or("expired")?}
        else{
            let username=request.get("username").and_then(Value::as_str).and_then(crate::accounts::login::username).ok_or("username")?;
            if !(12..=128).contains(&password.len())||password.contains('\0'){return Err("password");}
            let profile_id=match operation{
                "register"=>{self.store.rules().check(&username).map_err(|_|"username")?;let phc=hash(password).map_err(|_|"server")?;self.store.register_login(&username,&phc,timestamp).map_err(|_|"server")?.ok_or("taken")?.id},
                "login"=>{let known=self.store.login_hash(&username).map_err(|_|"server")?;let accepted=verifies(password,known.as_ref().map_or(self.local.dummy.as_str(),|(_,phc)|phc.as_str()));if !accepted{return Err("credentials");}known.ok_or("credentials")?.0},
                _=>return Err("frame"),
            };self.store.rotate_session(None,Some(profile_id),timestamp).map_err(|_|"server")?.ok_or("server")?
        };
        let (profile,refresh)=session;
        if self.store.is_banned(profile.id).map_err(|_|"server")?{return Err("banned");}
        let expires=timestamp.saturating_add(15*60);let ticket=self.store.ticket_key().map_err(|_|"server")?.issue(profile.id,expires);
        Ok(serde_json::json!({"ticket":ticket,"refresh":refresh,"expires_at":expires,"user":{"id":profile.id.to_string(),"username":profile.name,"displayName":profile.name}}))
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]
    fn account_ban_refuses_verified_password_and_preexisting_refresh_token(){
        // Given a signed-in local account and its still-current refresh token.
        let auth=Auth::local_accounts(crate::accounts::Store::in_memory()).unwrap();
        let request=serde_json::json!({"op":"register","username":"player_one"});
        let session=auth.account_operation(&request,"a long test password").unwrap();
        let player=session["user"]["id"].as_str().unwrap().parse().unwrap();
        let admin=auth.store.register_login("owner_one","hash",now()).unwrap().unwrap();
        // When an authenticated administrator commits its account ban.
        auth.store.ban_account(player,admin.id,&crate::accounts::moderation::Reason::parse("Test account ban").unwrap(),now()).unwrap();
        // Then neither verified credentials nor the old refresh token grant access.
        let login=serde_json::json!({"op":"login","username":"player_one"});
        assert_eq!(auth.account_operation(&login,"a wrong test password"),Err("credentials"));
        assert_eq!(auth.account_operation(&login,"a long test password"),Err("banned"));
        assert_eq!(auth.account_operation(&serde_json::json!({"op":"refresh","refresh":session["refresh"]}),""),Err("banned"));
    }
    #[test]fn password_hashes_are_argon2id_salted_and_never_plaintext(){let first=hash("a long test password").unwrap();let second=hash("a long test password").unwrap();assert_ne!(first,second);assert!(first.starts_with("$argon2id$v=19$m=65536,t=3,p=1$"));assert!(!first.contains("a long test password"));assert!(verifies("a long test password",&first));assert!(!verifies("wrong password",&first));}
    #[test]fn local_registration_login_refresh_and_logout_require_real_credentials(){let auth=Auth::local_accounts(crate::accounts::Store::in_memory()).unwrap();let request=serde_json::json!({"op":"register","username":"Player_one"});let registered=auth.account_operation(&request,"a long test password").unwrap();let login=serde_json::json!({"op":"login","username":"PLAYER_ONE"});assert_eq!(auth.account_operation(&login,"a wrong test password"),Err("credentials"));let signed=auth.account_operation(&login,"a long test password").unwrap();assert_eq!(signed["user"]["id"],registered["user"]["id"]);let refresh=signed["refresh"].as_str().unwrap();let renewed=auth.account_operation(&serde_json::json!({"op":"refresh","refresh":refresh}),"").unwrap();assert_eq!(auth.account_operation(&serde_json::json!({"op":"refresh","refresh":refresh}),""),Err("expired"));auth.account_operation(&serde_json::json!({"op":"logout","refresh":renewed["refresh"]}),"").unwrap();assert_eq!(auth.account_operation(&serde_json::json!({"op":"refresh","refresh":renewed["refresh"]}),""),Err("expired"));}
}
