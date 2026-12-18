// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Asking the router's port-forwarding service to do something: one SOAP call each (UPnP's
//! WANIPConnection, section 2.4), and reading its answer or its UPnP error code.
use super::Router;
use std::time::Duration;

/// How long one call may take.
const CALL_WITHIN: Duration = Duration::from_secs(5);
/// The largest answer read.
const LARGEST_ANSWER: u64 = 16 * 1024;
/// HTTP's "OK".
const OK: u16 = 200;

/// Why a call did not do what it asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The router said no, with its UPnP error code when it gave one.
    Refused(Option<u32>, String),
    /// No answer.
    Unreachable(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Refused(Some(code), why) => write!(f, "the router refused ({code} {why})"),
            Fault::Refused(None, why) => write!(f, "the router refused ({why})"),
            Fault::Unreachable(why) => write!(f, "the router did not answer ({why})"),
        }
    }
}

/// Calls `action` with `arguments` (in the order the service defines) and gives back the answer.
pub(crate) fn call(
    router: &Router,
    action: &str,
    arguments: &[(&str, &str)],
) -> Result<String, Fault> {
    let body = envelope(&router.service, action, arguments);
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(CALL_WITHIN))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .post(&router.control)
        .header("content-type", "text/xml; charset=\"utf-8\"")
        .header("soapaction", format!("\"{}#{action}\"", router.service))
        .send(body.as_bytes())
        .map_err(|error| Fault::Unreachable(error.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .with_config()
        .limit(LARGEST_ANSWER)
        .read_to_string()
        .map_err(|error| Fault::Unreachable(error.to_string()))?;
    if status == OK {
        return Ok(text);
    }
    let code = tag(&text, "errorCode").and_then(|code| code.trim().parse().ok());
    let why = tag(&text, "errorDescription")
        .map_or_else(|| format!("HTTP {status}"), |why| why.trim().to_owned());
    Err(Fault::Refused(code, why))
}

/// The SOAP message of a call.
fn envelope(service: &str, action: &str, arguments: &[(&str, &str)]) -> String {
    let mut inner = String::new();
    for (name, value) in arguments {
        inner.push_str(&format!("<{name}>{}</{name}>", escape(value)));
    }
    format!(
        "<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{service}\">{inner}</u:{action}></s:Body></s:Envelope>\r\n"
    )
}

/// Text made safe inside an XML element.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The text inside the first element called `name` (with or without a namespace prefix).
pub(crate) fn tag<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let closing = format!("{name}>");
    let mut from = 0;
    while let Some(found) = text[from..].find(&closing) {
        let at = from + found;
        // `<name>` or `<prefix:name>`, never `</...>` nor a longer name ending the same way.
        let opening = text[..at].rfind('<').is_some_and(|open| {
            let prefix = &text[open + 1..at];
            prefix.is_empty()
                || (prefix.ends_with(':') && !prefix.starts_with('/') && !prefix.contains(' '))
        });
        let start = at + closing.len();
        if opening {
            let end = text[start..].find("</")?;
            return Some(&text[start..start + end]);
        }
        from = start;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_found_with_or_without_a_prefix_and_never_by_their_end() {
        let answer = "<s:Envelope><s:Body><u:GetExternalIPAddressResponse><NewExternalIPAddress>203.0.113.7</NewExternalIPAddress></u:GetExternalIPAddressResponse></s:Body></s:Envelope>";
        assert_eq!(tag(answer, "NewExternalIPAddress"), Some("203.0.113.7"));
        let fault = "<s:Fault><detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>718</errorCode><errorDescription>ConflictInMappingEntry</errorDescription></UPnPError></detail></s:Fault>";
        assert_eq!(tag(fault, "errorCode"), Some("718"));
        assert_eq!(tag("<a:x>1</a:x>", "x"), Some("1"));
        assert_eq!(tag("</x>", "x"), None);
        assert_eq!(tag("nothing", "x"), None);
    }

    #[test]
    fn a_call_names_its_action_and_escapes_its_arguments() {
        let message = envelope(
            "urn:schemas-upnp-org:service:WANIPConnection:1",
            "AddPortMapping",
            &[("NewPortMappingDescription", "a<b&c")],
        );
        assert!(message.contains(
            "<u:AddPortMapping xmlns:u=\"urn:schemas-upnp-org:service:WANIPConnection:1\">"
        ));
        assert!(
            message.contains("<NewPortMappingDescription>a&lt;b&amp;c</NewPortMappingDescription>")
        );
    }
}
