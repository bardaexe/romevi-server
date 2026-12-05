//! Server-issued identities and fenced simulation ownership; no title handles.
use serde::{Deserialize,Serialize};
use crate::{Connection,Error,resource};
pub mod link;
pub mod actors;
pub const MAX_ENTITIES:usize=512;
pub const MAX_VISIBLE:usize=24;
pub const MAX_REPORTS:usize=8;
pub const INTEREST:f32=180.0;
#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="kebab-case")]
pub enum Kind {Pedestrian,Vehicle,Police}
#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="kebab-case")]
pub enum Task {Wander,Drive,Parked,Hold}
#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pose {pub position:[f32;3],pub heading:f32,pub velocity:[f32;3]}
impl Pose {
    pub fn valid(&self)->bool{
        self.position.iter().all(|n|n.is_finite()&&n.abs()<=30000.0)&&self.heading.is_finite()&&self.heading.abs()<=std::f32::consts::TAU&&self.velocity.iter().all(|n|n.is_finite()&&n.abs()<=120.0)
    }
    pub fn distance_squared(&self,other:[f32;3])->f32{self.position.iter().zip(other).map(|(a,b)|(a-b).powi(2)).sum()}
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Spawn {pub key:String,pub kind:Kind,pub model:u64,pub pose:Pose,pub task:Task}
impl Spawn {
    pub fn valid(&self)->bool{
        !self.key.is_empty()&&self.key.len()<=64&&self.key.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'-'|b'_'))&&self.model!=0&&self.pose.valid()&&
        match self.kind{Kind::Vehicle=>matches!(self.task,Task::Drive|Task::Parked|Task::Hold),Kind::Pedestrian|Kind::Police=>matches!(self.task,Task::Wander|Task::Hold)}
    }
}
#[derive(Clone,Debug,Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entity {pub id:u64,pub kind:Kind,pub model:u64,pub pose:Pose,pub task:Task,pub owner:Option<u64>,pub generation:u64}
#[derive(Clone,Copy,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {pub id:u64,pub generation:u64,pub sequence:u64,pub pose:Pose}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct Update {pub world:String,pub capabilities:u8,pub reports:Vec<Report>}
#[derive(Clone,Debug,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {pub world:String,pub revision:u64,pub entities:Vec<Entity>}
pub const PEDESTRIANS:u8=1;
pub const VEHICLES:u8=2;
pub const POLICE:u8=4;
pub fn capability(kind:Kind)->u8{match kind{Kind::Pedestrian=>PEDESTRIANS,Kind::Vehicle=>VEHICLES,Kind::Police=>POLICE}}
impl Connection {
    /// Reliable initial implementation. The DTOs also fence lossy/late reports.
    pub fn world_entities(&mut self,update:&Update)->Result<State,Error>{
        if update.reports.len()>MAX_REPORTS{return Err(Error::BadFrame);}
        if let Some(datagrams)=self.datagrams.as_mut().filter(|datagrams|!datagrams.expired()){
            let mut reports=update.reports.clone();let count=reports.len();if count>0{reports.rotate_left(datagrams.entity_cursor%count);}reports.truncate(4);
            let mut batch=Update{world:update.world.clone(),capabilities:update.capabilities,reports};
            loop {
                let frame=format!("WORLD {}",resource::encode(&serde_json::to_vec(&batch).map_err(|_|Error::BadFrame)?));
                if frame.len()<=crate::datagram::CHUNK {
                    if datagrams.send(crate::datagram::ENTITIES,&frame)?{datagrams.entity_cursor=datagrams.entity_cursor.wrapping_add(batch.reports.len());}
                    return Ok(datagrams.world.clone().filter(|state|state.world==update.world).unwrap_or(State{world:update.world.clone(),revision:0,entities:Vec::new()}));
                }
                if batch.reports.pop().is_none(){return Err(Error::BadFrame);}
            }
        }
        let payload=serde_json::to_vec(update).map_err(|_|Error::BadFrame)?;
        let frame=format!("WORLD {}",resource::encode(&payload));
        self.wire.write(&frame)?;
        let response=self.wire.read()?;let mut parts=response.split_whitespace();
        match parts.next(){Some("ERROR")=>return Err(Error::from_code(parts.next().ok_or(Error::BadFrame)?)),Some("WORLD")=>{},_=>return Err(Error::BadFrame)}
        let payload=parts.next().ok_or(Error::BadFrame)?;if parts.next().is_some(){return Err(Error::BadFrame);}
        let state:State=serde_json::from_slice(&resource::decode(payload)?).map_err(|_|Error::BadFrame)?;
        if state.world!=update.world||state.entities.len()>MAX_VISIBLE||state.entities.iter().any(|entity|entity.id==0||entity.generation==0||entity.model==0||!entity.pose.valid()){return Err(Error::BadFrame);}
        Ok(state)
    }
}
