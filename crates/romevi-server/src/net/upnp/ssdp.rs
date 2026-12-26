// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Finding the home router (UPnP's SSDP search) and its port-forwarding service (its device
//! description). The router is whoever answers on the home network, so it is held to that: only
//! a home address is spoken to, only the one that answered, and only short replies are read.
use super::{Router, local_toward, soap::tag};
use romevi_session::lan::is_home;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket},
    time::{Duration, Instant},
};

/// Where routers listen for searches: SSDP's multicast address and port (UPnP Device
/// Architecture 1.1, section 1.3).
pub(crate) const SEARCH_ADDRESS: SocketAddr =
    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900));
/// What is searched for: internet gateways, both versions.
const SEARCHED: [&str; 2] = [
    "urn:schemas-upnp-org:device:InternetGatewayDevice:1",
    "urn:schemas-upnp-org:device:InternetGatewayDevice:2",
];
/// The services that forward ports, best first.
pub(crate) const SERVICES: [&str; 3] = [
    "urn:schemas-upnp-org:service:WANIPConnection:2",
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
];
/// The seconds a router may wait before it answers (SSDP's `MX`).
const ANSWER_WITHIN_SECONDS: u64 = 2;
/// The largest search answer read.
const LARGEST_ANSWER: usize = 2048;
/// The largest device description read.
pub(crate) const LARGEST_DESCRIPTION: u64 = 64 * 1024;
/// How long reading the device description may take.
const DESCRIPTION_WITHIN: Duration = Duration::from_secs(3);
/// The `http://` that starts every address a router gives.
const HTTP: &str = "http://";

/// How long to wait after a failed read, so that one which fails again and again costs nothing.
const AFTER_A_FAILED_READ: Duration = Duration::from_millis(10);

/// Whether a read ended because nothing came in its time.
fn is_wait_over(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// The first router that answers a search sent to `search`, within `wait`: its control address
/// and service.
pub(crate) fn find(search: SocketAddr, wait: Duration) -> Option<Router> {
    let socket = UdpSocket::bind(local_toward(search.ip())).ok()?;
    for searched in SEARCHED {
        let message = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: {SEARCH_ADDRESS}\r\nMAN: \"ssdp:discover\"\r\nMX: {ANSWER_WITHIN_SECONDS}\r\nST: {searched}\r\n\r\n"
        );
        socket.send_to(message.as_bytes(), search).ok()?;
    }
    let deadline = Instant::now() + wait;
    let mut buffer = [0u8; LARGEST_ANSWER];
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        socket
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        let (read, from) = match socket.recv_from(&mut buffer) {
            Ok(received) => received,
            Err(error) if is_wait_over(&error) => return None,
            // A closed port that answered the search, which Windows reports as a failed read: the
            // router may still answer.
            Err(_) => {
                std::thread::sleep(AFTER_A_FAILED_READ);
                continue;
            }
        };
        let Some(location) = location(&buffer[..read], from.ip()) else {
            continue;
        };
        if let Some(router) = describe(&location, from.ip()) {
            return Some(router);
        }
    }
    None
}

/// The description's address in a search answer from `from`: only when `from` is at home and
/// the address is on `from` itself.
fn location(answer: &[u8], from: IpAddr) -> Option<String> {
    if !is_home(from) {
        return None;
    }
    let text = std::str::from_utf8(answer).ok()?;
    let location = text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("location")
            .then(|| value.trim().to_owned())
    })?;
    (host_of(&location)? == from).then_some(location)
}

/// The IP address an `http://` address names (no names: a router gives its address).
pub(crate) fn host_of(address: &str) -> Option<IpAddr> {
    let rest = address.strip_prefix(HTTP)?;
    let authority = rest.split('/').next()?;
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => host,
        _ => authority,
    };
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse()
        .ok()
}

/// Reads the description at `location` and finds a port-forwarding service in it.
fn describe(location: &str, router: IpAddr) -> Option<Router> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(DESCRIPTION_WITHIN))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent.get(location).call().ok()?;
    let text = response
        .body_mut()
        .with_config()
        .limit(LARGEST_DESCRIPTION)
        .read_to_string()
        .ok()?;
    service(&text, location, router)
}

/// The best port-forwarding service of a description read from `location`, whose control
/// address must be on `router`.
pub(crate) fn service(description: &str, location: &str, router: IpAddr) -> Option<Router> {
    let blocks: Vec<&str> = description.split("<service>").skip(1).collect();
    SERVICES.iter().find_map(|wanted| {
        blocks.iter().find_map(|block| {
            if tag(block, "serviceType")?.trim() != *wanted {
                return None;
            }
            let control = absolute(tag(block, "controlURL")?.trim(), location)?;
            (host_of(&control)? == router).then(|| Router {
                control,
                service: (*wanted).to_owned(),
            })
        })
    })
}

/// `path` made absolute against the description's address `location`.
fn absolute(path: &str, location: &str) -> Option<String> {
    if path.starts_with(HTTP) {
        return Some(path.to_owned());
    }
    let rest = location.strip_prefix(HTTP)?;
    let authority = rest.split('/').next()?;
    let slash = if path.starts_with('/') { "" } else { "/" };
    Some(format!("{HTTP}{authority}{slash}{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPTION: &str = "<root><device><serviceList>\
        <service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/l3f</controlURL></service>\
        <service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>/ppp</controlURL></service>\
        <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>ctl/IPConn</controlURL></service>\
        </serviceList></device></root>";

    #[test]
    fn the_best_service_is_chosen_and_its_control_address_made_whole() {
        let router: IpAddr = "192.168.1.1".parse().unwrap();
        let found = service(DESCRIPTION, "http://192.168.1.1:5000/rootDesc.xml", router).unwrap();
        assert_eq!(found.service, SERVICES[1]);
        assert_eq!(found.control, "http://192.168.1.1:5000/ctl/IPConn");
        // A control address elsewhere than the router is not followed.
        let elsewhere = DESCRIPTION.replace("ctl/IPConn", "http://203.0.113.5/ctl");
        let ppp = service(&elsewhere, "http://192.168.1.1:5000/d.xml", router).unwrap();
        assert_eq!(ppp.service, SERVICES[2]);
        assert_eq!(ppp.control, "http://192.168.1.1:5000/ppp");
    }

    #[test]
    fn a_search_answer_counts_from_home_and_about_its_sender_only() {
        let answer = b"HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nLocation: http://192.168.1.1:5000/rootDesc.xml\r\n\r\n";
        let router: IpAddr = "192.168.1.1".parse().unwrap();
        assert_eq!(
            location(answer, router).as_deref(),
            Some("http://192.168.1.1:5000/rootDesc.xml")
        );
        assert_eq!(location(answer, "192.168.1.9".parse().unwrap()), None);
        assert_eq!(location(answer, "8.8.8.8".parse().unwrap()), None);
        assert_eq!(
            host_of("http://[fd00::1]:80/x"),
            Some("fd00::1".parse().unwrap())
        );
        assert_eq!(host_of("https://192.168.1.1/x"), None);
        assert_eq!(host_of("http://router.local/x"), None);
    }
}
