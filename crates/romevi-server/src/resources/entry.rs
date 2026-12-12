//! A selected profile is not an applied native character.
use std::{collections::BTreeMap,time::{Duration,Instant}};
use romevi_session::{Error,Transform,resource::Event};
use serde_json::{Value,json};

const PREPARE_TIME:Duration=Duration::from_secs(120);
#[derive(Clone,Debug)]
pub(super) struct Prepared {pub slot:u8,pub selection:String,pub spawn:Transform}
struct Pending {prepared:Prepared,expires:Instant,entered:bool}
#[derive(Default)]
pub(super) struct Entries(BTreeMap<u64,Pending>);

fn spawn(data:&Value)->Option<Transform>{
    let value=data.get("spawn")?;
    let position:[f32;3]=serde_json::from_value(value.get("position")?.clone()).ok()?;
    let heading:f32=serde_json::from_value(value.get("heading")?.clone()).ok()?;
    if position.iter().any(|n|!n.is_finite()||n.abs()>30000.0)||!heading.is_finite()||heading.abs()>std::f32::consts::TAU||!crate::validate::HEIGHT.contains(&position[2]){return None;}
    Transform::new(position,heading).ok()
}
impl Entries {
    pub fn remove(&mut self,id:u64){self.0.remove(&id);}
    pub fn selected(&mut self,id:u64,event:&mut Event,now:Instant)->Result<(),Error>{
        self.remove(id);
        let slot=event.args.first().and_then(Value::as_u64).and_then(|n|u8::try_from(n).ok()).filter(|n|(1..=3).contains(n)).ok_or(Error::Resource)?;
        let data=event.args.get_mut(1).and_then(Value::as_object_mut).ok_or(Error::Resource)?;
        data.remove("selection");
        let mut bytes=[0;16];getrandom::fill(&mut bytes).map_err(|_|Error::Resource)?;
        let selection=bytes.iter().map(|byte|format!("{byte:02x}")).collect::<String>();
        data.insert("selection".into(),json!(selection));
        // Missing/invalid operator coordinates can still save the profile, but
        // can never authorize native entry or import the player's single-player pose.
        if let Some(spawn)=spawn(&event.args[1]){
            self.0.insert(id,Pending{prepared:Prepared{slot,selection,spawn},expires:now+PREPARE_TIME,entered:false});
        }
        Ok(())
    }
    pub fn acknowledgement(&self,id:u64,args:&[Value],now:Instant)->Option<Prepared>{
        let pending=self.0.get(&id)?;
        if args.len()!=2||args[0].as_u64()!=Some(u64::from(pending.prepared.slot))||args[1].as_str()!=Some(pending.prepared.selection.as_str())||(!pending.entered&&now>=pending.expires){return None;}
        Some(pending.prepared.clone())
    }
    pub fn confirm(&mut self,id:u64,prepared:&Prepared)->Option<Event>{
        let pending=self.0.get_mut(&id)?;
        if pending.prepared.selection!=prepared.selection||pending.prepared.slot!=prepared.slot{return None;}
        pending.entered=true;
        Some(Event{name:"dar:characterEntered".into(),args:vec![json!(prepared.slot),json!(prepared.selection)]})
    }
}

#[cfg(test)]mod tests {
    use super::*;
    fn selected()->Event{Event{name:"dar:characterSelected".into(),args:vec![json!(1),json!({"spawn":{"position":[1,2,10],"heading":0}})]}}
    #[test]
    fn stale_foreign_wrong_slot_and_expired_acknowledgements_cannot_enter(){
        let now=Instant::now();let mut entries=Entries::default();let mut event=selected();entries.selected(1,&mut event,now).unwrap();
        let token=event.args[1]["selection"].clone();let ack=vec![json!(1),token.clone()];
        assert!(entries.acknowledgement(1,&ack,now).is_some());assert!(entries.acknowledgement(2,&ack,now).is_none());
        assert!(entries.acknowledgement(1,&[json!(2),token],now).is_none());assert!(entries.acknowledgement(1,&ack,now+PREPARE_TIME).is_none());
        entries.selected(1,&mut event,now).unwrap();assert!(entries.acknowledgement(1,&ack,now).is_none());
        let ack=vec![json!(1),event.args[1]["selection"].clone()];entries.remove(1);assert!(entries.acknowledgement(1,&ack,now).is_none());
    }
    #[test]
    fn selection_without_a_valid_server_spawn_never_authorizes_entry(){
        let now=Instant::now();let mut entries=Entries::default();let mut event=selected();event.args[1].as_object_mut().unwrap().remove("spawn");
        entries.selected(1,&mut event,now).unwrap();assert!(entries.acknowledgement(1,&[json!(1),event.args[1]["selection"].clone()],now).is_none());
    }
    #[test]
    fn confirmation_matches_the_prepared_entry_and_is_repeatable(){
        let now=Instant::now();let mut entries=Entries::default();let mut event=selected();entries.selected(1,&mut event,now).unwrap();
        let ack=vec![json!(1),event.args[1]["selection"].clone()];let prepared=entries.acknowledgement(1,&ack,now).unwrap();
        assert_eq!(entries.confirm(1,&prepared).unwrap().args,ack);assert_eq!(entries.confirm(1,&prepared).unwrap().args,ack);
    }
}
