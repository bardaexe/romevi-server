use crate::{Error, resource::Event};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
pub mod entities;
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Environment {
    pub schema: u32,
    pub id: String,
    pub seconds: u32,
    pub weather: u32,
    pub revision: u64,
}
impl Environment {
    pub fn parse(value: &serde_json::Value) -> Result<Self, Error> {
        let state: Self = serde_json::from_value(value.clone()).map_err(|_| Error::BadFrame)?;
        if state.schema != 1
            || state.id.len() != 32
            || !state.id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || state.seconds >= 86400
        {
            return Err(Error::BadFrame);
        }
        Ok(state)
    }
}
static ENVIRONMENT: Mutex<Option<Environment>> = Mutex::new(None);
pub fn clear() {
    *ENVIRONMENT
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
}
// Metadata updates only replace owned values; they never call the native
// owner. A busy update must not look like leaving the current server world.
pub fn current() -> Option<Environment> {
    ENVIRONMENT.lock().ok()?.clone()
}
pub fn receive(events: &[Event]) -> Result<(), Error> {
    for event in events.iter().filter(|event| event.name == "romevi:world") {
        let state = Environment::parse(event.args.first().ok_or(Error::BadFrame)?)?;
        let mut current = ENVIRONMENT.lock().map_err(|_| Error::BadFrame)?;
        if current
            .as_ref()
            .is_none_or(|previous| previous.id != state.id || previous.revision <= state.revision)
        {
            *current = Some(state);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_solo_or_malformed_clock_data() {
        assert!(Environment::parse(&serde_json::json!({"schema":1,"id":"a".repeat(32),"seconds":86400,"weather":0,"revision":1})).is_err());
    }
}
#[cfg(test)]
mod contention_tests {
    use super::*;
    #[test]
    fn a_network_update_does_not_make_the_current_world_disappear() {
        // Given a valid world while its network update holds the metadata lock.
        let expected = Environment {
            schema: 1,
            id: "a".repeat(32),
            seconds: 0,
            weather: 0,
            revision: 1,
        };
        let mut update = ENVIRONMENT.lock().unwrap();
        *update = Some(expected.clone());
        let (send, receive) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || send.send(current()).unwrap());
        // When the native owner samples that world during the update.
        let early = receive.recv_timeout(std::time::Duration::from_millis(50));
        drop(update);
        let observed = early.unwrap_or_else(|_| {
            receive
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap()
        });
        reader.join().unwrap();
        *ENVIRONMENT.lock().unwrap() = None;
        // Then contention cannot masquerade as leaving the server world.
        assert_eq!(observed, Some(expected));
    }
}
