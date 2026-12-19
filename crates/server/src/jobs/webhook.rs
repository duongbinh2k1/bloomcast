//! Calling a job's webhook when it finishes (ADR 0006): only hosts and
//! ports the operator allowed, never a private address behind a host name,
//! no redirects, no proxy, an HMAC signature when a secret is set.
//!
//! `BLOOMCAST_WEBHOOK_HOSTS` entries are `host`, `host:port`, an IP literal
//! (`10.0.0.5`, `[fd00::1]:8443`) or `*`. An entry without a port allows the
//! scheme's default port (80 for http, 443 for https). A host name is
//! resolved before each attempt and refused when any of its addresses is
//! loopback, private, link-local, unique-local or unspecified; the request
//! then goes to the addresses checked, so a second DNS answer cannot point
//! it elsewhere. To call a receiver on an internal address, list that
//! address as an IP literal; `*` turns every check off.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::http::header;
use sha2::{Digest, Sha256};

use crate::{ApiError, AppState};

use super::store::{Delivery, Destination};

/// Pauses before the second and third attempts.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];

/// Time limit for one call.
const TIMEOUT: Duration = Duration::from_secs(10);

/// One `BLOOMCAST_WEBHOOK_HOSTS` entry.
#[derive(Debug, PartialEq, Eq)]
enum Allowed {
    Any,
    Host { host: Host, port: Option<u16> },
}

#[derive(Debug, PartialEq, Eq)]
enum Host {
    /// Lowercase.
    Name(String),
    Ip(IpAddr),
}

impl Host {
    /// A URL's host (`url` writes IPv6 in brackets).
    fn of_url(host: &str) -> Self {
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        match bare.parse::<IpAddr>() {
            Ok(ip) => Self::Ip(ip),
            Err(_) => Self::Name(host.to_ascii_lowercase()),
        }
    }
}

impl Allowed {
    fn parse(entry: &str) -> Result<Self, String> {
        if entry == "*" {
            return Ok(Self::Any);
        }
        if let Ok(addr) = entry.parse::<SocketAddr>() {
            return Ok(Self::Host {
                host: Host::Ip(addr.ip()),
                port: Some(addr.port()),
            });
        }
        if let Ok(ip) = entry
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
        {
            return Ok(Self::Host {
                host: Host::Ip(ip),
                port: None,
            });
        }
        let (name, port) = match entry.rsplit_once(':') {
            Some((name, port)) => {
                let port = port
                    .parse::<u16>()
                    .ok()
                    .filter(|p| *p != 0)
                    .ok_or_else(|| format!("\"{entry}\": the port must be 1 to 65535"))?;
                (name, Some(port))
            }
            None => (entry, None),
        };
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
        if !valid {
            return Err(format!(
                "\"{entry}\" is not a host, host:port, IP address or *"
            ));
        }
        Ok(Self::Host {
            host: Host::Name(name.to_ascii_lowercase()),
            port,
        })
    }
}

/// Checks every `BLOOMCAST_WEBHOOK_HOSTS` entry, at start-up.
pub(crate) fn check_allowlist(hosts: &[String]) -> Result<(), String> {
    hosts
        .iter()
        .try_for_each(|entry| Allowed::parse(entry).map(|_| ()))
        .map_err(|e| format!("BLOOMCAST_WEBHOOK_HOSTS: {e}"))
}

/// Where `url` may be called, when the operator allows its host and port.
pub(crate) fn check(hosts: &[String], url: &str) -> Result<Destination, ApiError> {
    if hosts.is_empty() {
        return Err(ApiError::bad_request(
            "webhooks are off on this server (the operator sets BLOOMCAST_WEBHOOK_HOSTS); poll the job instead",
        ));
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| ApiError::bad_request(format!("webhook \"{url}\" is not a URL: {e}")))?;
    let default_port = match parsed.scheme() {
        "http" => 80,
        "https" => 443,
        _ => return Err(ApiError::bad_request("a webhook must be an http(s) URL")),
    };
    let host_text = parsed.host_str().unwrap_or_default();
    let host = Host::of_url(host_text);
    let port = parsed.port().unwrap_or(default_port);
    // An unchecked match (`*` or an IP literal) wins over a host name.
    let mut screen = None;
    for entry in hosts {
        let Ok(allowed) = Allowed::parse(entry) else {
            continue;
        };
        let matched = match &allowed {
            Allowed::Any => Some(false),
            Allowed::Host {
                host: allowed_host,
                port: allowed_port,
            } => (*allowed_host == host && allowed_port.unwrap_or(default_port) == port)
                .then_some(matches!(allowed_host, Host::Name(_))),
        };
        screen = match (screen, matched) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (seen, None) => seen,
            (_, Some(true)) => Some(true),
        };
    }
    match screen {
        Some(screen) => Ok(Destination {
            url: parsed.into(),
            screen,
        }),
        None => Err(ApiError::bad_request(format!(
            "webhook host \"{host_text}\" port {port} is not allowed on this server"
        ))),
    }
}

/// Whether `ip` is reachable on the internet: not loopback, private,
/// shared (100.64/10), link-local, unique-local, unspecified, broadcast or
/// multicast (IPv4 inside IPv6 is judged as IPv4).
pub(crate) fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || a == 0
                || (a == 100 && b & 0xc0 == 64))
        }
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return false;
            }
            let segments = v6.segments();
            // NAT64 (64:ff9b::/96) carries an IPv4 address too.
            let nat64 = segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0];
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            if nat64 {
                let [.., c, d, e, f] = v6.octets();
                return is_public(IpAddr::from([c, d, e, f]));
            }
            let first = segments[0];
            // Unique local fc00::/7, link-local fe80::/10, site-local fec0::/10.
            !(first & 0xfe00 == 0xfc00 || first & 0xffc0 == 0xfe80 || first & 0xffc0 == 0xfec0)
        }
    }
}

/// Why an attempt could not be made.
enum Refused {
    /// The host resolves to an address webhooks may not reach: final.
    Address(String),
    /// Resolving or setting up failed: worth another attempt.
    Other(String),
}

/// A client for one attempt: no redirects, no proxy, and for a screened
/// host, pinned to the addresses just checked.
async fn client(to: &Destination) -> Result<reqwest::Client, Refused> {
    let builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(TIMEOUT);
    let builder = if to.screen {
        let url = reqwest::Url::parse(&to.url).map_err(|e| Refused::Other(e.to_string()))?;
        let host = url.host_str().unwrap_or_default().to_string();
        let port = url.port_or_known_default().unwrap_or(80);
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|e| Refused::Other(format!("cannot resolve {host}: {e}")))?
            .collect();
        if addrs.is_empty() {
            return Err(Refused::Other(format!("{host} has no address")));
        }
        if let Some(bad) = addrs.iter().find(|a| !is_public(a.ip())) {
            return Err(Refused::Address(format!(
                "{host} resolves to {}, a loopback, private or link-local address (list it as an IP address in BLOOMCAST_WEBHOOK_HOSTS to allow it)",
                bad.ip()
            )));
        }
        builder.resolve_to_addrs(&host, &addrs)
    } else {
        builder
    };
    builder.build().map_err(|e| Refused::Other(e.to_string()))
}

/// Posts the job's final status, up to three times until a 2xx answer.
pub(crate) async fn deliver(state: &AppState, id: &str) {
    let pauses = std::iter::once(Duration::ZERO).chain(RETRY_DELAYS);
    for (attempt, pause) in pauses.enumerate() {
        tokio::time::sleep(pause).await;
        let Ok(Some((to, body))) = state.jobs.with(id, |job| {
            let status = job.status(state.jobs.ttl());
            job.webhook
                .as_ref()
                .map(|w| (w.to.clone(), status.to_string()))
        }) else {
            return;
        };
        let (delivered, error, final_) = match client(&to).await {
            Ok(client) => {
                let (delivered, error) = post(state, &client, &to.url, id, body).await;
                (delivered, error, false)
            }
            Err(Refused::Address(reason)) => (false, Some(reason), true),
            Err(Refused::Other(reason)) => (false, Some(reason), false),
        };
        if let Some(reason) = &error {
            tracing::warn!(job = id, attempt = attempt + 1, %reason, "webhook not delivered");
        }
        let last = final_ || attempt == RETRY_DELAYS.len();
        let _ = state.jobs.with(id, |job| {
            if let Some(webhook) = &mut job.webhook {
                webhook.attempts += 1;
                webhook.error = error;
                if delivered {
                    webhook.delivery = Delivery::Delivered;
                } else if last {
                    webhook.delivery = Delivery::Failed;
                }
            }
        });
        if delivered || last {
            return;
        }
    }
}

/// One POST: whether it got a 2xx answer, else why not.
async fn post(
    state: &AppState,
    client: &reqwest::Client,
    url: &str,
    id: &str,
    body: String,
) -> (bool, Option<String>) {
    let mut request = client
        .post(url)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-bloomcast-job", id);
    if let Some(secret) = &state.config.webhook_secret {
        let signature = hex(&hmac_sha256(secret.as_bytes(), body.as_bytes()));
        request = request.header("x-bloomcast-signature", format!("sha256={signature}"));
    }
    match request.body(body).send().await {
        Ok(response) if response.status().is_success() => (true, None),
        Ok(response) => (false, Some(format!("status {}", response.status()))),
        Err(e) => (false, Some(e.to_string())),
    }
}

/// HMAC-SHA256 (RFC 2104).
fn hmac_sha256(key: &[u8], message: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 64;
    let mut block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        block[..digest.len()].copy_from_slice(&digest);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = Sha256::new()
        .chain_update(block.map(|b| b ^ 0x36))
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(block.map(|b| b ^ 0x5c))
        .chain_update(inner)
        .finalize()
        .to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test cases 2 and 6 (a key longer than the block).
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    fn hosts(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|e| e.to_string()).collect()
    }

    #[test]
    fn only_allowed_hosts_get_webhooks() {
        let allowed = hosts(&["hooks.example.com"]);
        let ok = check(&allowed, "https://hooks.example.com/done").unwrap();
        assert!(ok.screen);
        assert!(check(&allowed, "https://HOOKS.example.com/x").is_ok());
        assert!(check(&allowed, "http://169.254.169.254/latest").is_err());
        assert!(check(&allowed, "file:///etc/passwd").is_err());
        assert!(check(&[], "https://hooks.example.com/done").is_err());
        let any = check(&hosts(&["*"]), "http://anything.test:9999/").unwrap();
        assert!(!any.screen);
    }

    #[test]
    fn ports_must_match_the_entry_or_the_default() {
        let allowed = hosts(&["hooks.example.com", "api.example.com:8443"]);
        assert!(check(&allowed, "https://hooks.example.com:443/").is_ok());
        assert!(check(&allowed, "http://hooks.example.com/").is_ok());
        assert!(check(&allowed, "https://hooks.example.com:8080/").is_err());
        assert!(check(&allowed, "https://api.example.com:8443/").is_ok());
        assert!(check(&allowed, "https://api.example.com/").is_err());
    }

    #[test]
    fn ip_literals_listed_are_not_screened() {
        let allowed = hosts(&["127.0.0.1:8080", "[::1]", "10.0.0.5"]);
        let local = check(&allowed, "http://127.0.0.1:8080/hook").unwrap();
        assert!(!local.screen);
        assert!(check(&allowed, "http://127.0.0.1/hook").is_err());
        assert!(!check(&allowed, "http://[::1]/hook").unwrap().screen);
        // The same address written as a number is still that address.
        assert!(check(&allowed, "http://167772165/").is_ok());
        assert!(check(&allowed, "http://10.0.0.6/").is_err());
    }

    #[test]
    fn allowlist_entries_are_checked() {
        assert!(
            check_allowlist(&hosts(&["a.example", "b.example:80", "[fd00::1]:1", "*"])).is_ok()
        );
        assert!(check_allowlist(&hosts(&["a.example:http"])).is_err());
        assert!(check_allowlist(&hosts(&["a.example:0"])).is_err());
        assert!(check_allowlist(&hosts(&["http://a.example"])).is_err());
    }

    #[test]
    fn internal_addresses_are_not_public() {
        for internal in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fd00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "64:ff9b::a9fe:a9fe",
        ] {
            assert!(!is_public(internal.parse().unwrap()), "{internal}");
        }
        for public in [
            "93.184.216.34",
            "1.1.1.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
        ] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
    }
}
