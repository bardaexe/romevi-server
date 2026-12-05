use std::sync::Mutex;
use serde::{Deserialize,Serialize};
use crate::{Error,Mode,resource::Event};
pub mod entities;
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct Environment {pub schema:u32,pub id:String,pub seconds:u32,pub weather:u32,pub revision:u64}
impl Environment {
    pub fn parse(value:&serde_json::Value)->Result<Self,Error>{
        let state:Self=serde_json::from_value(value.clone()).map_err(|_|Error::BadFrame)?;
        if state.schema!=1 || state.id.len()!=32 || !state.id.bytes().all(|byte|byte.is_ascii_hexdigit()) || state.seconds>=86400{return Err(Error::BadFrame);}
        Ok(state)
    }
}
static ENVIRONMENT:Mutex<Option<Environment>>=Mutex::new(None);
pub fn clear(){*ENVIRONMENT.lock().unwrap_or_else(|error|error.into_inner())=None;}
pub fn current()->Option<Environment>{ENVIRONMENT.try_lock().ok()?.clone()}
pub fn receive(mode:Mode,events:&[Event])->Result<(),Error>{
    if mode!=Mode::FreeRoam{clear();return Ok(());}
    for event in events.iter().filter(|event|event.name=="leonida:world"){
        let state=Environment::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut current=ENVIRONMENT.lock().map_err(|_|Error::BadFrame)?;
        if current.as_ref().is_none_or(|previous|previous.id!=state.id || previous.revision<=state.revision){*current=Some(state);}
    }
    Ok(())
}
#[cfg(test)]mod tests{use super::*;#[test]fn rejects_solo_or_malformed_clock_data(){assert!(Environment::parse(&serde_json::json!({"schema":1,"id":"a".repeat(32),"seconds":86400,"weather":0,"revision":1})).is_err());}}
