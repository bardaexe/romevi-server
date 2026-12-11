use std::{io::{BufRead, BufReader, Write}, net::SocketAddr, path::PathBuf, process::{Child, Command, Stdio}, time::{Duration, Instant}};
use romevi_session::{Connection, Role, resource::{Event, cache::Cache}};

struct Fixture { child: Child, root: PathBuf, address: SocketAddr }
impl Fixture {
    fn start() -> Self {
        let root = std::env::temp_dir().join(format!("romevi-resources-tcp-{}",std::process::id()));
        std::fs::create_dir_all(root.join("chat")).unwrap();
        std::fs::write(root.join("server.cfg"),"ensure chat\n").unwrap();
        std::fs::write(root.join("chat/fxmanifest.lua"),"server_script 'server.lua'; client_script 'client.lua'; file 'large.txt'").unwrap();
        std::fs::write(root.join("chat/server.lua"),"RegisterNetEvent('chat:send',function(text) TriggerClientEvent('chat:message',-1,source,text) end)").unwrap();
        std::fs::write(root.join("chat/client.lua"),"RegisterNetEvent('chat:message',function() end)").unwrap();
        std::fs::write(root.join("chat/large.txt"),"chunk\n".repeat(4000)).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_romevi-server"))
            .args(["serve","--listen","127.0.0.1:0","--mode","free-roam","--config"])
            .arg(root.join("server.cfg")).arg("--resources").arg(&root).arg("--script-database").arg(root.join("framework.sqlite"))
            .arg("--world-database").arg(root.join("world.sqlite"))
            .env_remove("ROMEVI_COOP_HOST_KEY").env_remove("ROMEVI_COOP_GUEST_KEY")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let mut banner=String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut banner).unwrap();
        let address=banner.split_whitespace().find_map(|word|word.parse().ok()).expect("address in banner");
        Self {child,root,address}
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.child.kill().unwrap(); self.child.wait().unwrap();
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn two_headless_clients_download_cache_reload_and_exchange_script_events() {
    let mut fixture=Fixture::start();
    let mut a=Connection::join(fixture.address,Role::Guest,"alice","").unwrap();
    let mut b=Connection::join(fixture.address,Role::Guest,"bob","").unwrap();
    let cache=Cache::new(&fixture.root.join("cache"),&fixture.address.to_string()).unwrap();
    let bundles=cache.sync(&mut a).unwrap();
    assert_eq!(bundles.len(),1);
    assert!(!bundles[0].files.contains_key("server.lua"));
    assert_eq!(bundles[0].files["large.txt"],"chunk\n".repeat(4000).as_bytes());
    let old=bundles[0].info.version_hash.clone();
    assert_eq!(cache.sync(&mut a).unwrap()[0].info.version_hash,old);
    b.send_event(&Event::new("chat:send",vec![serde_json::json!("hello from bob")]).unwrap()).unwrap();
    let received=a.snapshot().unwrap();
    assert!(received.events.iter().any(|e|e.name=="chat:message" && e.args[1]=="hello from bob"));
    let next=a.snapshot().unwrap();
    assert!(!next.events.iter().any(|event|event.name=="chat:message"));
    assert!(next.events.iter().any(|event|event.name=="romevi:world"));
    assert!(b.snapshot().unwrap().events.iter().any(|e|e.name=="chat:message"));
    std::fs::write(fixture.root.join("chat/client.lua"),"RegisterNetEvent('chat:message',function(text) assert(text) end)").unwrap();
    fixture.child.stdin.as_mut().unwrap().write_all(b"refresh\n").unwrap();
    let until=Instant::now()+Duration::from_secs(3);
    while a.resources().unwrap()[0].version_hash==old { assert!(Instant::now()<until); }
    let changed=cache.sync(&mut a).unwrap();
    assert_ne!(changed[0].info.version_hash,old);
    assert!(String::from_utf8_lossy(&changed[0].files["client.lua"]).contains("assert(text)"));
    drop(a); drop(b);
}
