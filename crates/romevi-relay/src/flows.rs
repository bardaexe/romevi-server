// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The relay's flow table: one flow per player socket address, and the budgets that admit new
//! flows and limit known ones. Pure: the time is an argument.
//!
//! A flow is unverified until a frame from the server for it carries the verified bit (the
//! server finished that connection's handshake). New flows need a first packet that looks like
//! QUIC ([`may_start_flow`]) and room in three budgets (all addresses, the sender's IP, the
//! table); unverified flows get a low packet rate, verified ones a high one. When the table is
//! full the oldest unverified flow makes room; a verified flow is never evicted for a new one.

use crate::{budget::Bucket, link::Stats, quic_look::may_start_flow};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    time::{Duration, Instant},
};

/// A flow ends after this long without a packet either way.
pub const FLOW_LIFETIME: Duration = Duration::from_secs(30);
/// An IPv6 sender counts as its /64 network.
const IPV6_NETWORK_BITS: u32 = 64;
/// The per-IP new-flow budget's burst, in seconds of its rate.
const PER_IP_BURST_SECONDS: f64 = 2.0;
/// Bytes a second in one megabit a second.
const BYTES_PER_MEGABIT: f64 = 125_000.0;
/// The share of `relay_to_server_mbit` unverified flows may use.
const UNVERIFIED_SHARE: f64 = 0.1;

/// The limits of relay.toml (`[limits]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowLimits {
    /// New flows a second, all addresses together.
    pub new_flows_per_second: u32,
    /// New flows a second from one IP (an IPv6 /64), with a burst of twice that.
    pub new_flows_per_ip: u32,
    /// Flows at once from one IP.
    pub flows_per_ip: u32,
    /// Flows at once.
    pub max_flows: u32,
    /// Packets a second from a player whose handshake has not finished.
    pub unverified_packets_per_second: u32,
    /// Packets a second from a verified player.
    pub packets_per_second: u32,
    /// Megabits a second to the game server, all flows together; 0 for no cap.
    pub to_server_mbit: u32,
}

impl Default for FlowLimits {
    fn default() -> Self {
        Self {
            new_flows_per_second: 100,
            new_flows_per_ip: 8,
            flows_per_ip: 32,
            max_flows: 8192,
            unverified_packets_per_second: 30,
            packets_per_second: 2000,
            to_server_mbit: 0,
        }
    }
}

struct Flow {
    sender: IpAddr,
    verified: bool,
    packets: Bucket,
    last: Instant,
}

struct Sender {
    flows: u32,
    new: Bucket,
}

/// The caps on bytes to the server, when relay.toml sets one.
struct ByteCaps {
    all: Bucket,
    unverified: Bucket,
}

/// Every flow, the budgets, and what was counted.
pub struct Flows {
    limits: FlowLimits,
    flows: HashMap<SocketAddr, Flow>,
    senders: HashMap<IpAddr, Sender>,
    new: Bucket,
    bytes: Option<ByteCaps>,
    counts: Stats,
}

/// The IP a sender counts as: an IPv4 address, or an IPv6 address's /64 network.
fn sender(address: &SocketAddr) -> IpAddr {
    match address.ip().to_canonical() {
        IpAddr::V6(ip) => {
            let network = u128::from(ip) >> IPV6_NETWORK_BITS << IPV6_NETWORK_BITS;
            IpAddr::V6(Ipv6Addr::from(network))
        }
        ip => ip,
    }
}

impl Flows {
    /// An empty table with these limits.
    pub fn new(now: Instant, limits: FlowLimits) -> Self {
        let bytes = (limits.to_server_mbit > 0).then(|| {
            let rate = f64::from(limits.to_server_mbit) * BYTES_PER_MEGABIT;
            ByteCaps {
                all: Bucket::per_second(now, rate),
                unverified: Bucket::per_second(now, rate * UNVERIFIED_SHARE),
            }
        });
        Self {
            limits,
            flows: HashMap::new(),
            senders: HashMap::new(),
            new: Bucket::per_second(now, f64::from(limits.new_flows_per_second)),
            bytes,
            counts: Stats::default(),
        }
    }

    /// Whether a player's packet goes on to the server: a known flow within its rates, or a new
    /// flow the budgets admit.
    pub fn admit(&mut self, now: Instant, from: SocketAddr, packet: &[u8]) -> bool {
        let admitted = if self.flows.contains_key(&from) {
            let passed = self.within_rates(now, from, packet.len());
            if !passed {
                self.counts.refused_rate += 1;
            }
            passed
        } else {
            let started = self.start(now, from, packet);
            if !started {
                self.counts.refused_new += 1;
            }
            started
        };
        if admitted {
            self.counts.bytes_to_server += packet.len() as u64;
        }
        admitted
    }

    fn within_rates(&mut self, now: Instant, from: SocketAddr, bytes: usize) -> bool {
        let flow = self.flows.get_mut(&from).expect("a known flow");
        if !flow.packets.take(now, 1.0) {
            return false;
        }
        if let Some(caps) = &mut self.bytes {
            let bytes = bytes as f64;
            if !flow.verified && !caps.unverified.take(now, bytes) {
                return false;
            }
            if !caps.all.take(now, bytes) {
                return false;
            }
        }
        flow.last = now;
        true
    }

    /// A new flow, if its first packet looks like QUIC and the budgets have room.
    fn start(&mut self, now: Instant, from: SocketAddr, packet: &[u8]) -> bool {
        if !may_start_flow(packet) {
            return false;
        }
        let ip = sender(&from);
        match self.senders.get_mut(&ip) {
            Some(known) => {
                if known.flows >= self.limits.flows_per_ip || !known.new.take(now, 1.0) {
                    return false;
                }
                if !self.new.take(now, 1.0) {
                    return false;
                }
            }
            // An unknown sender is kept only once the budget of all addresses let it in, so a
            // flood from many spoofed addresses makes no state.
            None => {
                if self.limits.flows_per_ip == 0 || !self.new.take(now, 1.0) {
                    return false;
                }
                let rate = f64::from(self.limits.new_flows_per_ip);
                let mut new = Bucket::new(now, rate, rate * PER_IP_BURST_SECONDS);
                if !new.take(now, 1.0) {
                    return false;
                }
                self.senders.insert(ip, Sender { flows: 0, new });
            }
        }
        if !self.make_room() {
            return false;
        }
        self.senders.get_mut(&ip).expect("the sender").flows += 1;
        let rate = f64::from(self.limits.unverified_packets_per_second);
        let mut packets = Bucket::per_second(now, rate);
        packets.take(now, 1.0);
        self.flows.insert(
            from,
            Flow {
                sender: ip,
                verified: false,
                packets,
                last: now,
            },
        );
        true
    }

    /// Room for one more flow: the oldest unverified flow goes when the table is full.
    fn make_room(&mut self) -> bool {
        if self.flows.len() < self.limits.max_flows as usize {
            return true;
        }
        let oldest = self
            .flows
            .iter()
            .filter(|(_, flow)| !flow.verified)
            .min_by_key(|(_, flow)| flow.last)
            .map(|(address, _)| *address);
        match oldest {
            Some(address) => {
                self.remove(address);
                true
            }
            None => false,
        }
    }

    fn remove(&mut self, address: SocketAddr) {
        if let Some(flow) = self.flows.remove(&address)
            && let Some(sender) = self.senders.get_mut(&flow.sender)
        {
            sender.flows = sender.flows.saturating_sub(1);
        }
    }

    /// Whether the server's packet for `player` goes out: only to an address that has a flow
    /// (it sent first). The verified bit verifies the flow.
    pub fn reply(
        &mut self,
        now: Instant,
        player: SocketAddr,
        verified: bool,
        bytes: usize,
    ) -> bool {
        let rate = f64::from(self.limits.packets_per_second);
        let Some(flow) = self.flows.get_mut(&player) else {
            return false;
        };
        if verified && !flow.verified {
            flow.verified = true;
            flow.packets = Bucket::per_second(now, rate);
        }
        flow.last = now;
        self.counts.bytes_to_players += bytes as u64;
        true
    }

    /// Ends the flows unheard for [`FLOW_LIFETIME`], and forgets senders with nothing left.
    pub fn sweep(&mut self, now: Instant) {
        let idle: Vec<SocketAddr> = self
            .flows
            .iter()
            .filter(|(_, flow)| now.saturating_duration_since(flow.last) >= FLOW_LIFETIME)
            .map(|(address, _)| *address)
            .collect();
        for address in idle {
            self.remove(address);
        }
        self.senders
            .retain(|_, sender| sender.flows > 0 || !sender.new.full(now));
    }

    /// Whether `player` has a flow, and whether it is verified.
    pub fn flow(&self, player: &SocketAddr) -> Option<bool> {
        self.flows.get(player).map(|flow| flow.verified)
    }

    /// The counts for `STATS`.
    pub fn stats(&self) -> Stats {
        Stats {
            flows: self.flows.len() as u64,
            verified: self.flows.values().filter(|flow| flow.verified).count() as u64,
            ..self.counts
        }
    }
}

#[cfg(test)]
mod tests;
