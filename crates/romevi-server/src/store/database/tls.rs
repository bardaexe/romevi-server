// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Whether the connection to a database is encrypted, and how its certificate is checked: against
//! the public authorities and the owner's own (`ca_file`), never not at all.

use super::{NoLink, Options, settings::Tls};
use rustls::{
    ClientConfig, RootCertStore,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, pem::PemObject},
};
use std::{
    net::{IpAddr, ToSocketAddrs},
    sync::Arc,
};

/// How a database is reached.
pub(super) struct Way {
    /// The addresses its name stands for, at least one. The connection goes to one of these and
    /// the name is not looked up again: another answer might be a place `encrypted` is wrong for.
    pub addresses: Vec<IpAddr>,
    pub encrypted: bool,
}

/// Looks the database's address up and says whether the connection is to be encrypted. With `tls
/// = "auto"` it is unless every address of the database is on this PC or in a private network,
/// where few databases have a certificate.
pub(super) fn way(options: &Options) -> Result<Way, NoLink> {
    let lost = |why: &str| NoLink {
        why: format!("the address {} was not found: {why}", options.host),
        lasting: false,
    };
    let place = (options.host.as_str(), options.port);
    let found = place.to_socket_addrs().map_err(|e| lost(&e.to_string()))?;
    let addresses: Vec<IpAddr> = found.map(|address| address.ip()).collect();
    if addresses.is_empty() {
        return Err(lost("the name stands for none"));
    }
    let encrypted = match options.tls {
        Tls::On => true,
        Tls::Off => false,
        Tls::Auto => !addresses.iter().copied().all(is_near),
    };
    Ok(Way {
        addresses,
        encrypted,
    })
}

/// Whether `address` is this PC or in a private network.
fn is_near(address: IpAddr) -> bool {
    match address.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

/// The library's own way of encrypting, chosen once for the program: more than one is built in.
pub(super) fn choose_provider() {
    // An error says that one is chosen already.
    let _ = aws_lc_rs::default_provider().install_default();
}

/// How a PostgreSQL connection is encrypted.
pub(super) fn client(options: &Options) -> Result<ClientConfig, NoLink> {
    let wrong = |why: String| NoLink { why, lasting: true };
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Some(path) = &options.ca_file {
        let bad = |error: &dyn std::fmt::Display| {
            wrong(format!("the ca_file {}: {error}", path.display()))
        };
        let certificates = CertificateDer::pem_file_iter(path).map_err(|error| bad(&error))?;
        for certificate in certificates {
            let certificate = certificate.map_err(|error| bad(&error))?;
            roots.add(certificate).map_err(|error| bad(&error))?;
        }
    }
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|error| wrong(error.to_string()))?;
    Ok(config.with_root_certificates(roots).with_no_client_auth())
}

/// What is said when the encrypted connection itself failed.
pub(super) fn hint(why: &str) -> String {
    let own = "the database's certificate is not trusted: name the file of the authority that signed it with ca_file under [database]";
    let lower = why.to_ascii_lowercase();
    if lower.contains("certificate") {
        format!("{why} ({own})")
    } else if lower.contains("does not support tls") || lower.contains("does not support ssl") {
        format!(
            "{why} (a database outside your network needs TLS; tls = \"off\" under [database] sends everything readable by others)"
        )
    } else {
        why.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_that_was_judged_is_the_one_connected_to() {
        let judged = |host: &str, tls: Tls| {
            let way = way(&Options {
                host: host.into(),
                tls,
                ..Options::sqlite(std::path::Path::new("unused"))
            });
            way.map(|way| (way.addresses, way.encrypted)).unwrap()
        };
        let (near, far) = ("10.0.0.5", "8.8.8.8");
        let address = |text: &str| vec![text.parse::<IpAddr>().unwrap()];
        assert_eq!(judged(near, Tls::Auto), (address(near), false));
        assert_eq!(judged(far, Tls::Auto), (address(far), true));
        assert_eq!(judged(near, Tls::On), (address(near), true));
        assert_eq!(judged(far, Tls::Off), (address(far), false));
    }

    #[test]
    fn only_this_pc_and_private_networks_go_without_tls() {
        for near in [
            "127.0.0.1",
            "::1",
            "10.0.0.5",
            "192.168.1.9",
            "172.17.0.2",
            "fd00::1",
        ] {
            assert!(is_near(near.parse().unwrap()), "{near}");
        }
        for far in ["8.8.8.8", "172.32.0.1", "2606:4700::1111", "::ffff:1.1.1.1"] {
            assert!(!is_near(far.parse().unwrap()), "{far}");
        }
    }
}
