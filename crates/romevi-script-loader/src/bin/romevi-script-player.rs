//! Headless resource test client, independent of the installed game.
use romevi_script_loader::{Action, Output, Plugin};
use romevi_session::{
    Connection, Pushed,
    resource::{Event, cache::Cache},
};
use std::{
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let address: SocketAddr = args
        .next()
        .ok_or("usage: romevi-script-player address runtime.dll cache-home [name]")?
        .parse()?;
    let module = PathBuf::from(args.next().ok_or("runtime DLL path required")?);
    let home = PathBuf::from(args.next().ok_or("cache home required")?);
    let name = args.next().unwrap_or_else(|| "scriptplayer".into());
    let key = std::env::var("ROMEVI_SERVER_KEY").unwrap_or_default();
    let ticket = std::env::var("ROMEVI_TICKET").ok();
    let mut connection = Connection::join_as(address, &name, &key, ticket.as_deref())?;
    let state = connection.snapshot()?;
    connection.report_loaded(state.world_epoch)?;
    let mut plugin = Plugin::load(&module, None)?;
    for bundle in Cache::new(&home, &address.to_string())?.sync(&mut connection)? {
        output(&mut connection, plugin.start(&bundle)?)?;
    }
    let listener = connection.listen()?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        connection.snapshot()?;
        let next = Instant::now() + Duration::from_millis(50);
        while let Some(pushed) = listener.wait(next.saturating_duration_since(Instant::now())) {
            match pushed {
                Pushed::Events(events) => {
                    for event in events {
                        output(&mut connection, plugin.event(&event)?)?;
                    }
                }
                Pushed::Packets(_) => {}
                Pushed::Closed(error) => return Err(error.into()),
            }
        }
        output(&mut connection, plugin.tick(start.elapsed())?)?;
    }
    Ok(())
}

fn output(connection: &mut Connection, output: Output) -> Result<(), Box<dyn std::error::Error>> {
    for error in output.errors {
        eprintln!("Script callback failed: {error}");
    }
    for action in output.events {
        match action {
            Action::Log { resource, message } => println!("[{resource}] {message}"),
            Action::Server(event) => {
                connection.send_event(&Event::new(&event.name, event.args)?)?;
            }
            Action::Local(_)
            | Action::Client { .. }
            | Action::Drop { .. }
            | Action::Teleport { .. } => return Err("invalid client runtime direction".into()),
        }
    }
    Ok(())
}
