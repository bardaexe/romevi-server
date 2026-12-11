//! Login credentials and hashed refresh tokens share the local profiles database.
use super::{Store,Profile,PROFILES,NAMES,TableDefinition,ReadableTable};
use anyhow::{Context,bail};
use sha2::{Digest,Sha256};
const LOGINS:TableDefinition<&str,u64>=TableDefinition::new("account_logins_v1");
const PASSWORDS:TableDefinition<u64,&str>=TableDefinition::new("account_passwords_v1");
const SESSIONS:TableDefinition<&str,&str>=TableDefinition::new("account_refresh_v1");
pub(super) fn ready(write:&redb::WriteTransaction)->anyhow::Result<()>{write.open_table(LOGINS)?;write.open_table(PASSWORDS)?;write.open_table(SESSIONS)?;Ok(())}
pub(crate) fn username(value:&str)->Option<String>{((3..=20).contains(&value.len())&&value.bytes().all(|byte|byte.is_ascii_alphanumeric()||byte==b'_')).then(||value.to_ascii_lowercase())}
fn digest(token:&str)->String{Sha256::digest(token.as_bytes()).iter().map(|byte|format!("{byte:02x}")).collect()}
fn session(record:&str)->Option<(u64,u64)>{let (id,expires)=record.split_once('\t')?;Some((id.parse().ok()?,expires.parse().ok()?))}
fn token()->anyhow::Result<String>{let mut bytes=[0;32];getrandom::fill(&mut bytes).map_err(|_|anyhow::anyhow!("random source unavailable"))?;Ok(format!("r1.{}",bytes.iter().map(|byte|format!("{byte:02x}")).collect::<String>()))}
impl Store{
    pub(crate) fn login_hash(&self,login:&str)->anyhow::Result<Option<(u64,String)>>{let read=self.db.begin_read()?;let logins=read.open_table(LOGINS)?;let Some(id)=logins.get(login)?.map(|value|value.value())else{return Ok(None);};let passwords=read.open_table(PASSWORDS)?;Ok(passwords.get(id)?.map(|value|(id,value.value().to_owned())))}
    pub(crate) fn register_login(&self,login:&str,phc:&str,now:u64)->anyhow::Result<Option<Profile>>{
        self.rules.check(login).map_err(|_|anyhow::anyhow!("username rejected"))?;
        let write=self.db.begin_write()?;
        let profile={
            let mut logins=write.open_table(LOGINS)?;let mut passwords=write.open_table(PASSWORDS)?;let mut profiles=write.open_table(PROFILES)?;let mut names=write.open_table(NAMES)?;
            if logins.get(login)?.is_some()||names.get(login)?.is_some(){return Ok(None);}
            let mut chosen=None;for _ in 0..8{let mut bytes=[0;8];getrandom::fill(&mut bytes).map_err(|_|anyhow::anyhow!("random source unavailable"))?;let id=u64::from_le_bytes(bytes)|(1u64<<63);if profiles.get(id)?.is_none(){chosen=Some(id);break;}}
            let id=chosen.context("account id allocation failed")?;
            let profile=Profile{id,name:login.into(),character:None,discord_name:String::new(),first_seen:now,last_seen:now};
            profiles.insert(id,profile.record().as_str())?;names.insert(login,id)?;logins.insert(login,id)?;passwords.insert(id,phc)?;profile
        };write.commit()?;Ok(Some(profile))
    }
    /// Rotate atomically: a refresh token can be exchanged successfully once.
    pub(crate) fn rotate_session(&self,previous:Option<&str>,id:Option<u64>,now:u64)->anyhow::Result<Option<(Profile,String)>>{
        let new_token=token()?;let hash=digest(&new_token);let write=self.db.begin_write()?;
        let result={
            let mut sessions=write.open_table(SESSIONS)?;let mut profiles=write.open_table(PROFILES)?;
            let expired=sessions.iter()?.filter_map(|row|match row{Ok((key,value)) if session(value.value()).is_none_or(|(_,expiry)|expiry<=now)=>Some(Ok(key.value().to_owned())),Ok(_)=>None,Err(error)=>Some(Err(error))}).collect::<Result<Vec<_>,_>>()?;
            for key in expired{sessions.remove(key.as_str())?;}
            let profile_id=if let Some(previous)=previous{
                if previous.len()!=67||!previous.starts_with("r1."){return Ok(None);}
                let old_hash=digest(previous);let found=sessions.get(old_hash.as_str())?.and_then(|row|session(row.value()));let Some((id,_))=found else{return Ok(None);};sessions.remove(old_hash.as_str())?;id
            }else{id.context("profile id required")?};
            let mut count=0usize;let mut owned=0usize;for row in sessions.iter()?{let (_,value)=row?;count=count.saturating_add(1);if session(value.value()).is_some_and(|(id,_)|id==profile_id){owned=owned.saturating_add(1);}}
            if count>=16384||owned>=16{bail!("session limit reached");}
            let record=profiles.get(profile_id)?.map(|row|row.value().to_owned()).context("profile missing")?;let mut profile=Profile::parse(profile_id,&record)?;profile.last_seen=now;
            profiles.insert(profile_id,profile.record().as_str())?;let expiry=now.saturating_add(30*24*60*60);sessions.insert(hash.as_str(),format!("{profile_id}\t{expiry}").as_str())?;
            (profile,new_token)
        };write.commit()?;Ok(Some(result))
    }
    pub(crate) fn revoke_session(&self,token:&str)->anyhow::Result<()>{if token.len()!=67||!token.starts_with("r1."){return Ok(());}let write=self.db.begin_write()?;{write.open_table(SESSIONS)?.remove(digest(token).as_str())?;}write.commit()?;Ok(())}
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn credentials_are_local_unique_and_refresh_tokens_rotate(){let store=Store::in_memory();let profile=store.register_login("player_one","$argon2id$opaque-hash",100).unwrap().unwrap();assert!(store.register_login("player_one","other",100).unwrap().is_none());assert_eq!(username("PLAYER_ONE"),Some("player_one".into()));assert_eq!(store.login_hash("player_one").unwrap().unwrap().1,"$argon2id$opaque-hash");let (_,refresh)=store.rotate_session(None,Some(profile.id),100).unwrap().unwrap();let (_,next)=store.rotate_session(Some(&refresh),None,101).unwrap().unwrap();assert!(store.rotate_session(Some(&refresh),None,101).unwrap().is_none());store.revoke_session(&next).unwrap();assert!(store.rotate_session(Some(&next),None,102).unwrap().is_none());}
}
