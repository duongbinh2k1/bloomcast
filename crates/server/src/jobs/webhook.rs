//! Calling a job's webhook when it finishes (ADR 0006): only hosts the
//! operator allowed, no redirects, an HMAC signature when a secret is set.

use std::time::Duration;

use axum::http::header;
use sha2::{Digest, Sha256};

use crate::{ApiError, AppState};

use super::store::Delivery;

/// Pauses before the second and third attempts.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];

/// Time limit for one call.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);

/// `url` when the operator allows its host (`*` allows any).
pub(crate) fn check(hosts: &[String], url: &str) -> Result<String, ApiError> {
    if hosts.is_empty() {
        return Err(ApiError::bad_request(
            "webhooks are off on this server (the operator sets BLOOMCAST_WEBHOOK_HOSTS); poll the job instead",
        ));
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|e| ApiError::bad_request(format!("webhook \"{url}\" is not a URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ApiError::bad_request("a webhook must be an http(s) URL"));
    }
    let host = parsed.host_str().unwrap_or_default();
    if !hosts
        .iter()
        .any(|allowed| allowed == "*" || allowed.eq_ignore_ascii_case(host))
    {
        return Err(ApiError::bad_request(format!(
            "webhook host \"{host}\" is not allowed on this server"
        )));
    }
    Ok(parsed.into())
}

/// Posts the job's final status, up to three times until a 2xx answer.
pub(crate) async fn deliver(state: &AppState, id: &str) {
    let pauses = std::iter::once(Duration::ZERO).chain(RETRY_DELAYS);
    for (attempt, pause) in pauses.enumerate() {
        tokio::time::sleep(pause).await;
        let Ok(Some((url, body))) = state.jobs.with(id, |job| {
            let status = job.status(state.jobs.ttl());
            job.webhook
                .as_ref()
                .map(|w| (w.url.clone(), status.to_string()))
        }) else {
            return;
        };
        let mut request = state
            .http
            .post(&url)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-bloomcast-job", id);
        if let Some(secret) = &state.config.webhook_secret {
            let signature = hex(&hmac_sha256(secret.as_bytes(), body.as_bytes()));
            request = request.header("x-bloomcast-signature", format!("sha256={signature}"));
        }
        let outcome = request.body(body).send().await;
        let delivered = match &outcome {
            Ok(response) => response.status().is_success(),
            Err(_) => false,
        };
        if !delivered {
            let reason = match outcome {
                Ok(response) => format!("status {}", response.status()),
                Err(e) => e.to_string(),
            };
            tracing::warn!(job = id, attempt = attempt + 1, %reason, "webhook not delivered");
        }
        let last = attempt == RETRY_DELAYS.len();
        let _ = state.jobs.with(id, |job| {
            if let Some(webhook) = &mut job.webhook {
                webhook.attempts += 1;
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

    #[test]
    fn only_allowed_hosts_get_webhooks() {
        let hosts = vec!["hooks.example.com".to_string()];
        assert!(check(&hosts, "https://hooks.example.com/done").is_ok());
        assert!(check(&hosts, "https://HOOKS.example.com/x").is_ok());
        assert!(check(&hosts, "http://169.254.169.254/latest").is_err());
        assert!(check(&hosts, "file:///etc/passwd").is_err());
        assert!(check(&[], "https://hooks.example.com/done").is_err());
        assert!(check(&["*".to_string()], "http://anything.test/").is_ok());
    }
}
