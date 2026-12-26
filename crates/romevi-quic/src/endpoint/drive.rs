// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Driving the connections: their timers, what they send, and their events for the handles.

use std::time::Instant;

use quinn_proto::{ConnectionHandle, Dir, Event, StreamEvent};

use crate::connection::Reason;

use super::arrivals::Arrived;
use super::lock;
use super::state::State;

impl State {
    pub(super) fn drive(&mut self, now: Instant) {
        // Driving may mark more connections (endpoint events); run until quiet.
        while !self.dirty.is_empty() {
            for handle in std::mem::take(&mut self.dirty) {
                self.drive_one(handle, now);
            }
        }
    }

    pub(super) fn drive_one(&mut self, handle: usize, now: Instant) {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        entry.dirty = false;
        let mut drained = false;
        let mut notify = false;
        for _ in 0..2 {
            drained |= self.endpoint_events(handle);
            notify |= self.events(handle);
            if !self.transmit_all(handle, now) {
                break;
            }
        }
        let Some(entry) = self.entries.get_mut(&handle) else {
            return;
        };
        if notify {
            entry.slot.ready.notify_all();
        }
        let timer = entry.conn.poll_timeout();
        if timer != entry.timer {
            if let Some(old) = entry.timer {
                self.timers.remove(&(old, handle));
            }
            if let Some(new) = timer {
                self.timers.insert((new, handle));
            }
            entry.timer = timer;
        }
        if drained {
            self.remove(handle);
        }
    }

    /// Sends what the connection has to send; false if the socket is blocked.
    pub(super) fn transmit_all(&mut self, handle: usize, now: Instant) -> bool {
        if self.blocked.is_some() {
            if !self.starved.contains(&handle) {
                self.starved.push(handle);
            }
            return false;
        }
        let segments = self.link.max_segments();
        loop {
            let Some(entry) = self.entries.get_mut(&handle) else {
                return true;
            };
            let connected = entry.connected;
            let mut buffer = std::mem::take(&mut self.transmit);
            buffer.clear();
            let transmit = entry.conn.poll_transmit(now, segments, &mut buffer);
            self.transmit = buffer;
            let Some(transmit) = transmit else {
                return true;
            };
            if !self.send_transmit(&transmit, connected) {
                self.starved.push(handle);
                return false;
            }
        }
    }

    /// Hands the connection's endpoint events to the endpoint; true once it is drained.
    pub(super) fn endpoint_events(&mut self, handle: usize) -> bool {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return false;
        };
        let mut drained = false;
        while let Some(event) = entry.conn.poll_endpoint_events() {
            drained |= event.is_drained();
            if let Some(reply) = self.endpoint.handle_event(ConnectionHandle(handle), event) {
                entry.conn.handle_event(reply);
            }
        }
        drained
    }

    /// Handles the connection's application events; true if a handle may want to know.
    pub(super) fn events(&mut self, handle: usize) -> bool {
        let Some(entry) = self.entries.get_mut(&handle) else {
            return false;
        };
        let mut notify = false;
        while let Some(event) = entry.conn.poll() {
            notify = true;
            match event {
                Event::HandshakeDataReady => {}
                Event::Connected => {
                    entry.connected = true;
                    if let Some(seen) = &entry.seen
                        && let Some(key) = lock(seen).key
                    {
                        let _ = entry.slot.key.set(key);
                    }
                    if self.server && !self.closing {
                        if !self.by_arrival {
                            self.accepted.push_back(handle);
                        } else if entry.came_in() {
                            self.arrivals
                                .push_back(Arrived::Connected(handle, entry.slot.id));
                        }
                        self.notify_accept = true;
                    }
                }
                Event::ConnectionLost { reason } => {
                    let refused = entry.seen.as_ref().is_some_and(|seen| lock(seen).refused);
                    let _ = entry.slot.closed.set(Reason::from_quic(reason, refused));
                }
                Event::Stream(StreamEvent::Opened { dir }) => {
                    while let Some(id) = entry.conn.streams().accept(dir) {
                        if dir == Dir::Bi {
                            entry.incoming.push_back(id);
                            if self.by_arrival && entry.came_in() {
                                self.arrivals
                                    .push_back(Arrived::Stream(handle, entry.slot.id));
                                self.notify_accept = true;
                            }
                        }
                    }
                }
                Event::Stream(StreamEvent::Finished { id }) => {
                    entry.acknowledged.insert(id);
                }
                Event::Stream(_) => {}
                Event::DatagramReceived => {
                    // On the lanes they were taken as they came (`State::to_lane`).
                    if !entry.queued_datagrams {
                        entry.queued_datagrams = true;
                        self.datagrams.push_back(handle);
                        self.notify_datagrams = true;
                    }
                }
                Event::DatagramsUnblocked => {}
            }
        }
        notify
    }
}
