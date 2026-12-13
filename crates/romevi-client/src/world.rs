//! What the server orders this game to do with its own player: put them at their spawn
//! (`romevi:spawn`, answered with the spawn's token once done) and move them
//! (`romevi:teleport`). The session thread reads the orders from the server's events; the
//! game's main thread carries them out with the game's natives; the session thread sends
//! the answers. No resource script is involved on this side.

use std::collections::VecDeque;
use std::sync::Mutex;

use romevi_game::image::Image;
use romevi_session::resource::Event;
use serde_json::{Value, json};

const SPAWN: &str = "romevi:spawn";
const SPAWNED: &str = "romevi:spawned";
const TELEPORT: &str = "romevi:teleport";
/// Orders kept for the next frame; the server sends one at a time.
const KEPT: usize = 16;

#[derive(Clone, Debug, PartialEq)]
enum Order {
    Spawn {
        position: [f64; 3],
        /// Radians, as the server keeps headings.
        heading: f64,
        token: String,
    },
    Teleport {
        position: [f64; 3],
    },
}

static ORDERS: Mutex<VecDeque<Order>> = Mutex::new(VecDeque::new());
static DONE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn read(event: &Event) -> Option<Order> {
    let number = |value: &Value| value.as_f64().filter(|n| n.is_finite());
    match (event.name.as_str(), event.args.as_slice()) {
        (SPAWN, [place, Value::String(token)]) => Some(Order::Spawn {
            position: [
                number(place.get("x")?)?,
                number(place.get("y")?)?,
                number(place.get("z")?)?,
            ],
            heading: number(place.get("heading")?)?,
            token: token.clone(),
        }),
        (TELEPORT, [Value::Array(coords)]) if coords.len() == 3 => Some(Order::Teleport {
            position: [
                number(&coords[0])?,
                number(&coords[1])?,
                number(&coords[2])?,
            ],
        }),
        _ => None,
    }
}

/// From the session thread: the events of one synchronisation.
pub fn orders(events: &[Event]) {
    let Ok(mut orders) = ORDERS.lock() else {
        return;
    };
    for order in events.iter().filter_map(read) {
        if orders.len() == KEPT {
            orders.pop_front();
        }
        orders.push_back(order);
    }
}

/// For the session thread: the events that tell the server its spawns were carried out.
pub fn answers() -> Vec<Event> {
    DONE.lock()
        .map(|mut done| std::mem::take(&mut *done))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|token| Event::new(SPAWNED, vec![json!(token)]).ok())
        .collect()
}

/// The session ended: orders of that server are void.
pub fn clear() {
    if let Ok(mut orders) = ORDERS.lock() {
        orders.clear();
    }
    if let Ok(mut done) = DONE.lock() {
        done.clear();
    }
}

/// The natives that carry an order out, in order, given the player's ped.
fn steps(order: &Order, ped: &Value) -> Vec<(&'static str, Vec<Value>)> {
    let place = |position: &[f64; 3]| {
        (
            "SET_ENTITY_COORDS",
            vec![
                ped.clone(),
                json!({"x": position[0], "y": position[1], "z": position[2]}),
                json!(false),
                json!(false),
                json!(false),
                json!(false),
            ],
        )
    };
    match order {
        Order::Spawn {
            position, heading, ..
        } => vec![
            place(position),
            // The game's headings are degrees.
            (
                "SET_ENTITY_HEADING",
                vec![ped.clone(), json!(heading.to_degrees())],
            ),
        ],
        Order::Teleport { position } => vec![place(position)],
    }
}

/// Carry out what the server ordered. Once per frame, from the features' tick.
///
/// # Safety
/// Inside the framework's script scope (from `Owner::tick`), on the game's main thread.
pub unsafe fn tick(image: &Image) {
    let batch: Vec<Order> = match ORDERS.lock() {
        Ok(mut orders) => orders.drain(..).collect(),
        Err(_) => return,
    };
    for order in batch {
        // SAFETY: the caller's promise, passed on.
        let done = unsafe { crate::natives::run(image, "PLAYER_PED_ID", &[]) }
            .and_then(|results| {
                results
                    .into_iter()
                    .next()
                    .filter(|ped| !ped.is_null())
                    .ok_or_else(|| "the player has no ped yet".to_owned())
            })
            .and_then(|ped| {
                for (native, args) in steps(&order, &ped) {
                    // SAFETY: as above.
                    unsafe { crate::natives::run(image, native, &args) }?;
                }
                Ok(())
            });
        match (done, order) {
            (Ok(()), Order::Spawn { token, .. }) => {
                tracing::info!("placed at the spawn the server chose");
                if let Ok(mut done) = DONE.lock() {
                    done.push(token);
                }
            }
            (Ok(()), Order::Teleport { .. }) => {}
            // Not in the world yet: the same order is tried again next frame.
            (Err(error), order) => {
                tracing::debug!("an order of the server waits: {error}");
                if let Ok(mut orders) = ORDERS.lock()
                    && orders.len() < KEPT
                {
                    orders.push_back(order);
                }
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_s_events_become_orders_and_anything_else_is_ignored() {
        let spawn = Event::new(
            SPAWN,
            vec![
                json!({"x": 1.0, "y": 2.0, "z": 3.0, "heading": std::f64::consts::PI}),
                json!("aabb"),
            ],
        )
        .unwrap();
        let order = read(&spawn).unwrap();
        assert_eq!(
            order,
            Order::Spawn {
                position: [1.0, 2.0, 3.0],
                heading: std::f64::consts::PI,
                token: "aabb".into()
            }
        );
        let ped = json!("000000000000000000000000000000A1");
        let steps = steps(&order, &ped);
        assert_eq!(steps[0].0, "SET_ENTITY_COORDS");
        assert_eq!(
            steps[1],
            ("SET_ENTITY_HEADING", vec![ped.clone(), json!(180.0)])
        );
        // Every step is a call the game's own check accepts.
        for (name, args) in &steps {
            let native = romevi_session::natives::table().find(name).unwrap();
            let wire = romevi_session::natives::prepare(native, args).unwrap();
            let mut scratch = romevi_session::natives::Scratch::heap(1 << 16);
            romevi_session::natives::marshal(native, &wire, &mut scratch).unwrap();
        }
        let teleport = Event::new(TELEPORT, vec![json!([4.0, 5.0, 6.0])]).unwrap();
        assert_eq!(
            read(&teleport),
            Some(Order::Teleport {
                position: [4.0, 5.0, 6.0]
            })
        );
        for bad in [
            Event::new(SPAWN, vec![json!({"x": 1.0}), json!("t")]).unwrap(),
            Event::new(TELEPORT, vec![json!([1.0, 2.0])]).unwrap(),
            Event::new("chat:message", vec![json!("hi")]).unwrap(),
        ] {
            assert_eq!(read(&bad), None);
        }
    }
}
