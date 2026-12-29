// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! How much a connection keeps in flight: CUBIC, but never less than what a new connection may
//! send. CUBIC goes down to two packets a round trip on a line that loses some, as wireless does
//! without being full. The players' state is a small, steady stream that fits no such window: it
//! would wait in the queue and arrive old.

use std::any::Any;
use std::sync::Arc;
use std::time::Instant;

use quinn_proto::RttEstimator;
use quinn_proto::congestion::{Controller, ControllerFactory, ControllerMetrics, CubicConfig};

/// The least window, in packets: what RFC 9002 (7.2) lets every new connection send at once.
const LEAST_PACKETS: u64 = 10;

/// Makes [`Floored`] controllers.
#[derive(Default)]
pub(crate) struct FlooredCubic(Arc<CubicConfig>);

impl ControllerFactory for FlooredCubic {
    fn build(self: Arc<Self>, now: Instant, current_mtu: u16) -> Box<dyn Controller> {
        Box::new(Floored {
            inner: Arc::clone(&self.0).build(now, current_mtu),
            mtu: u64::from(current_mtu),
        })
    }
}

/// A controller whose window is at least [`LEAST_PACKETS`].
struct Floored {
    inner: Box<dyn Controller>,
    mtu: u64,
}

impl Controller for Floored {
    fn on_sent(&mut self, now: Instant, bytes: u64, last_packet_number: u64) {
        self.inner.on_sent(now, bytes, last_packet_number);
    }

    fn on_ack(
        &mut self,
        now: Instant,
        sent: Instant,
        bytes: u64,
        app_limited: bool,
        rtt: &RttEstimator,
    ) {
        self.inner.on_ack(now, sent, bytes, app_limited, rtt);
    }

    fn on_end_acks(
        &mut self,
        now: Instant,
        in_flight: u64,
        app_limited: bool,
        largest_packet_num_acked: Option<u64>,
    ) {
        self.inner
            .on_end_acks(now, in_flight, app_limited, largest_packet_num_acked);
    }

    fn on_congestion_event(
        &mut self,
        now: Instant,
        sent: Instant,
        is_persistent_congestion: bool,
        lost_bytes: u64,
    ) {
        self.inner
            .on_congestion_event(now, sent, is_persistent_congestion, lost_bytes);
    }

    fn on_mtu_update(&mut self, new_mtu: u16) {
        self.mtu = u64::from(new_mtu);
        self.inner.on_mtu_update(new_mtu);
    }

    fn window(&self) -> u64 {
        self.inner.window().max(LEAST_PACKETS * self.mtu)
    }

    fn metrics(&self) -> ControllerMetrics {
        let mut metrics = self.inner.metrics();
        metrics.congestion_window = self.window();
        metrics
    }

    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Self {
            inner: self.inner.clone_box(),
            mtu: self.mtu,
        })
    }

    fn initial_window(&self) -> u64 {
        self.inner.initial_window()
    }

    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const MTU: u16 = 1200;

    #[test]
    fn loss_after_loss_leaves_room_for_the_players_state() {
        let start = Instant::now();
        let mut floored = Arc::new(FlooredCubic::default()).build(start, MTU);
        let mut plain = Arc::new(CubicConfig::default()).build(start, MTU);
        assert_eq!(floored.window(), plain.window());
        for n in 1..=20 {
            let now = start + Duration::from_millis(100 * n);
            for controller in [&mut floored, &mut plain] {
                controller.on_congestion_event(now, now, false, u64::from(MTU));
            }
        }
        assert_eq!(plain.window(), 2 * u64::from(MTU));
        assert_eq!(floored.window(), LEAST_PACKETS * u64::from(MTU));
        assert_eq!(floored.clone_box().window(), floored.window());
    }
}
