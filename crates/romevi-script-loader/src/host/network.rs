//! Network-thread half: validated cache, resource refresh and event rate budget.
use super::hub;
use romevi_session::{
    Connection, Error,
    resource::{Event, MAX_EVENTS_PER_SECOND, MAX_PENDING, ResourceInfo, cache::Cache},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub struct Network {
    generation: u64,
    cache: Cache,
    resources: Vec<ResourceInfo>,
    refresh: Instant,
    next_send: Instant,
}
impl Network {
    /// Share the same generation guard and rate budget as client Lua events.
    pub fn enqueue(&mut self, event: Event) -> bool {
        super::outgoing(self.generation, event)
    }
    pub fn connect(connection: &mut Connection, home: &Path) -> Result<Self, Error> {
        let address = connection.channel_identity().0.to_string();
        let cache = Cache::new(home, &address)?;
        let bundles = cache.sync_with(connection, super::log).map_err(|error| {
            super::log(
                "resources",
                &format!("Resource synchronization failed: {error}"),
            );
            error
        })?;
        let resources = bundles.iter().map(|bundle| bundle.info.clone()).collect();
        let generation = hub()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .begin(bundles)?;
        Ok(Self {
            generation,
            cache,
            resources,
            refresh: Instant::now(),
            next_send: Instant::now(),
        })
    }
    pub fn exchange(
        &mut self,
        connection: &mut Connection,
        incoming: &[Event],
    ) -> Result<(), Error> {
        {
            let mut hub = hub().lock().unwrap_or_else(|error| error.into_inner());
            if let Some(session) = hub
                .session
                .as_mut()
                .filter(|session| session.generation == self.generation)
            {
                for event in incoming {
                    if session.incoming.len() == MAX_PENDING {
                        session.incoming.pop_front();
                    }
                    session.incoming.push_back(event.clone());
                }
            }
        }
        if Instant::now() >= self.next_send {
            let event = hub()
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .session
                .as_mut()
                .filter(|session| session.generation == self.generation)
                .and_then(|session| session.outgoing.pop_front());
            if let Some(event) = event {
                self.next_send = Instant::now()
                    + Duration::from_millis(
                        u64::try_from(1000 / MAX_EVENTS_PER_SECOND + 1)
                            .map_err(|_| Error::BadFrame)?,
                    );
                // A failed acknowledgement has unknown delivery status; do not
                // automatically repeat a potentially state-changing script request.
                connection.send_event(&event)?;
            }
        }
        if self.refresh.elapsed() >= Duration::from_secs(2) {
            self.refresh = Instant::now();
            if connection.resources()? != self.resources {
                let bundles = self
                    .cache
                    .sync_with(connection, super::log)
                    .map_err(|error| {
                        super::log("resources", &format!("Resource refresh failed: {error}"));
                        error
                    })?;
                self.resources = bundles.iter().map(|bundle| bundle.info.clone()).collect();
                if let Some(session) = hub()
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .session
                    .as_mut()
                    .filter(|session| session.generation == self.generation)
                {
                    session.bundles = Some(bundles);
                }
            }
        }
        Ok(())
    }
}
impl Drop for Network {
    fn drop(&mut self) {
        hub()
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .end(self.generation);
    }
}
