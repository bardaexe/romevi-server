//! Bounded title-thread mailbox. Local handles never cross this boundary.
use std::{collections::BTreeMap,sync::{Arc,Mutex,Weak}};
use super::{MAX_REPORTS,Pose,Report,State,Update};
#[derive(Clone)]
pub struct Scene {pub local:u64,pub state:State}
struct Mailbox {local:u64,capabilities:u8,scene:Option<State>,samples:BTreeMap<u64,Report>}
pub struct Link(Arc<Mutex<Mailbox>>);
static ACTIVE:Mutex<Weak<Mutex<Mailbox>>>=Mutex::new(Weak::new());
impl Link {
    pub fn begin(local:u64)->Self {
        let link=Self(Arc::new(Mutex::new(Mailbox{local,capabilities:0,scene:None,samples:BTreeMap::new()})));
        *ACTIVE.lock().unwrap_or_else(|error|error.into_inner())=Arc::downgrade(&link.0);link
    }
    pub fn request(&self,world:&str)->Update{
        let mut mailbox=self.0.lock().unwrap_or_else(|error|error.into_inner());
        if mailbox.scene.as_ref().is_some_and(|scene|scene.world!=world){mailbox.scene=None;mailbox.samples.clear();}
        Update{world:world.into(),capabilities:mailbox.capabilities,reports:mailbox.samples.values().copied().take(MAX_REPORTS).collect()}
    }
    pub fn receive(&self,state:State){
        let mut mailbox=self.0.lock().unwrap_or_else(|error|error.into_inner());
        if mailbox.scene.as_ref().is_some_and(|previous|previous.world==state.world&&previous.revision>state.revision){return;}
        let local=mailbox.local;
        mailbox.samples.retain(|id,report|state.entities.iter().any(|entity|entity.id==*id&&entity.generation==report.generation&&entity.owner==Some(local)));
        mailbox.scene=Some(state);
    }
}
impl Drop for Link {fn drop(&mut self){let mut active=ACTIVE.lock().unwrap_or_else(|error|error.into_inner());if active.ptr_eq(&Arc::downgrade(&self.0)){*active=Weak::new();}}}
fn active()->Option<Arc<Mutex<Mailbox>>>{ACTIVE.try_lock().ok()?.upgrade()}
pub fn scene()->Option<Scene>{let link=active()?;let mailbox=link.try_lock().ok()?;Some(Scene{local:mailbox.local,state:mailbox.scene.clone()?})}
pub fn capabilities(value:u8){if let Some(link)=active(){if let Ok(mut mailbox)=link.try_lock(){mailbox.capabilities=value&7;}}}
pub fn observe(id:u64,generation:u64,pose:Pose)->bool{
    let Some(link)=active() else{return false;};let Ok(mut mailbox)=link.try_lock() else{return false;};observe_in(&mut mailbox,id,generation,pose)
}
fn observe_in(mailbox:&mut Mailbox,id:u64,generation:u64,pose:Pose)->bool{
    if !pose.valid()||!mailbox.scene.as_ref().is_some_and(|scene|scene.entities.iter().any(|entity|entity.id==id&&entity.generation==generation&&entity.owner==Some(mailbox.local))){return false;}
    if !mailbox.samples.contains_key(&id)&&mailbox.samples.len()>=MAX_REPORTS{return false;}
    let previous=mailbox.samples.get(&id).map_or(0,|report|report.sequence);let Some(sequence)=previous.checked_add(1) else{return false;};
    mailbox.samples.insert(id,Report{id,generation,sequence,pose});true
}
#[cfg(test)]mod tests {
    use super::*;use crate::shared_world::entities::{Entity,Kind,Task};
    #[test]fn only_the_current_generation_owner_can_publish_title_observations(){
        let pose=Pose{position:[0.0;3],heading:0.0,velocity:[0.0;3]};let entity=Entity{id:3,kind:Kind::Pedestrian,model:1,driver_model:None,pose,task:Task::Wander,owner:Some(9),generation:4};
        let mut mailbox=Mailbox{local:9,capabilities:1,scene:Some(State{world:"a".repeat(32),revision:1,entities:vec![entity]}),samples:BTreeMap::new()};
        assert!(!observe_in(&mut mailbox,3,3,pose));assert!(!observe_in(&mut mailbox,8,4,pose));assert!(observe_in(&mut mailbox,3,4,pose));assert!(observe_in(&mut mailbox,3,4,pose));assert_eq!(mailbox.samples[&3].sequence,2);
        mailbox.local=10;assert!(!observe_in(&mut mailbox,3,4,pose));
    }
}
