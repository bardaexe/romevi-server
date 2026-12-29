// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The link to the portal: a thread that asks it for orders, one request after the other, each
//! held open there until there is an order or its time is up; and a thread for each order, which
//! answers it.
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};

use super::order::{self, Order, Outcome, Refusal};
use super::settings::Control;
use crate::config::Registry;
use crate::portal::{Portal, PortalError};

const LINK: &str = "/api/v1/game/panel/link";
const ANSWERS: &str = "/api/v1/game/panel/answers";
const FIGURES: &str = "/api/v1/game/panel/figures";

/// The form of orders and answers; the portal shows a server of another one as needing an update.
const FORM: u32 = 1;
/// How long one request may take: the portal holds it for 25 seconds.
const HELD_WITHIN: Duration = Duration::from_secs(40);
/// How long an answer may take to arrive: a piece of a backup on a slow line.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);
/// The most orders carried out at once; one more is refused.
const MOST_AT_ONCE: usize = 16;
/// The wait after a request that failed, doubled each time up to the longest.
const FIRST_PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
/// How often the settings are read again while they do not allow the portal anything.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// What takes the portal's orders: the running server or its keeper.
pub trait Takes: Send + Sync + 'static {
    /// `server` or `keeper`.
    fn part(&self) -> &'static str;
    /// How it is doing, told with every request. None when it is gone and the link ends.
    fn state(&self) -> Option<Value>;
    /// Carries `order` out; it was checked. Called on a thread of its own.
    fn carry_out(&self, order: &Order) -> Outcome;
}

/// What a link needs to know.
#[derive(Clone)]
pub struct Link {
    pub portal: Arc<Portal>,
    /// The file the configuration begins at: what the owner allows is read from it each time.
    pub config: PathBuf,
    pub registry: &'static Registry,
}

impl Link {
    /// Keeps the link for `taker` on a thread of its own until its state is none.
    pub fn keep(self, taker: Arc<dyn Takes>) -> std::io::Result<()> {
        thread::Builder::new()
            .name(format!("romevi-panel-{}", taker.part()))
            .spawn(move || self.run(&taker))
            .map(|_| ())
    }

    /// Sends the sums of whole hours, or of one so far, for this run. True when nothing is left to
    /// send: they arrived, the portal does not want them, or the owner does not send any.
    pub fn send_figures(&self, hours: Vec<Value>) -> bool {
        let Ok(control) = Control::now(&self.config, self.registry) else {
            return false;
        };
        if !control.enabled || !control.statistics {
            return true;
        }
        let body = json!({ "run": self.portal.instance(), "hours": hours });
        match self.portal.post_json(FIGURES, &body) {
            Ok(_) => true,
            Err(PortalError::Refused { .. }) => true,
            Err(_) => false,
        }
    }

    fn run(&self, taker: &Arc<dyn Takes>) {
        let running = Arc::new(AtomicUsize::new(0));
        let mut control = Control::NONE;
        // Files that cannot be read now (someone is editing them) leave the last word standing.
        let look = |control: &mut Control| {
            if let Ok(now) = Control::now(&self.config, self.registry) {
                *control = now;
            }
        };
        let mut pause = FIRST_PAUSE;
        let mut said = false;
        while let Some(state) = taker.state() {
            look(&mut control);
            if !control.enabled {
                thread::sleep(LOOK_AGAIN);
                continue;
            }
            match self.ask(taker.part(), &control, state) {
                Ok(orders) => {
                    (pause, said) = (FIRST_PAUSE, false);
                    if !orders.is_empty() {
                        // The request was held a while: what the owner allows now is what counts.
                        look(&mut control);
                    }
                    for order in orders {
                        self.hand_over(order, &control, taker, &running);
                    }
                }
                Err(error) => {
                    if !said {
                        debug!("portal", "no orders from the portal: {error}");
                        said = true;
                    }
                    thread::sleep(pause);
                    pause = (pause * 2).min(LONGEST_PAUSE);
                }
            }
        }
    }

    /// One request: the orders the portal has.
    fn ask(&self, part: &str, control: &Control, state: Value) -> Result<Vec<Order>, PortalError> {
        let rights: Vec<&str> = control.rights.iter().map(|right| right.name()).collect();
        let body = json!({
            "form": FORM,
            "part": part,
            "instance_id": self.portal.instance(),
            "rights": rights,
            "statistics": control.statistics,
            "state": state,
        });
        let reply = self.portal.post_within(LINK, &body, HELD_WITHIN)?;
        let orders = reply["orders"].as_array().cloned().unwrap_or_default();
        // One that does not read is left out: the portal's page hears that nothing answered.
        Ok(orders
            .into_iter()
            .filter_map(|order| serde_json::from_value(order).ok())
            .collect())
    }

    /// Checks `order` and has it carried out on a thread of its own, which answers.
    fn hand_over(
        &self,
        order: Order,
        control: &Control,
        taker: &Arc<dyn Takes>,
        running: &Arc<AtomicUsize>,
    ) {
        let turn = Turn::take(running);
        let busy = turn.before >= MOST_AT_ONCE;
        let allowed = match busy {
            true => Err(Refusal::failed("the server is busy with other orders")),
            false => order::check(&order, control),
        };
        let (portal, taker) = (Arc::clone(&self.portal), Arc::clone(taker));
        let work = move || {
            let _turn = turn;
            let outcome = allowed.and_then(|()| taker.carry_out(&order));
            let told = order::told(&order.id, &outcome);
            if let Err(error) = portal.post_within(ANSWERS, &told, ANSWERED_WITHIN) {
                debug!("portal", "an answer did not reach the portal: {error}");
            }
        };
        // One that does not start gives its turn back with `work`.
        let _ = thread::Builder::new()
            .name("romevi-order".into())
            .spawn(work);
    }
}

/// One order's place among those carried out at once, given back however it ends.
struct Turn {
    running: Arc<AtomicUsize>,
    /// How many there were before it.
    before: usize,
}

impl Turn {
    fn take(running: &Arc<AtomicUsize>) -> Self {
        let before = running.fetch_add(1, Ordering::AcqRel);
        Self {
            running: Arc::clone(running),
            before,
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.running.fetch_sub(1, Ordering::AcqRel);
    }
}
