//! Jobs kept in memory until they expire (ADR-0007).

use std::collections::HashMap;
use std::hash::BuildHasher;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::http::StatusCode;
use bloomcast_core::Diagnostic;
use serde_json::{Value, json};

use crate::ApiError;
use crate::request::Output;
use crate::store::{now_rfc3339, rfc3339};

/// One item's file.
pub(crate) struct Made {
    pub body: Bytes,
    pub content_type: &'static str,
    pub extension: &'static str,
    pub engine: &'static str,
    pub fallback: Option<String>,
    pub warnings: Vec<Diagnostic>,
}

pub(crate) enum Item {
    Pending,
    Done(Made),
    Failed { status: StatusCode, error: Value },
}

pub(crate) enum Delivery {
    Pending,
    Delivered,
    Failed,
}

pub(crate) struct Webhook {
    pub url: String,
    pub delivery: Delivery,
    pub attempts: u32,
}

pub(crate) struct Job {
    pub id: String,
    pub output: Output,
    created: String,
    /// When the last item ended, and as text.
    finished: Option<(Instant, u64)>,
    pub items: Vec<Item>,
    pub webhook: Option<Webhook>,
}

impl Job {
    pub(crate) fn new(id: String, output: Output, items: usize, webhook: Option<String>) -> Self {
        Self {
            id,
            output,
            created: now_rfc3339(),
            finished: None,
            items: (0..items).map(|_| Item::Pending).collect(),
            webhook: webhook.map(|url| Webhook {
                url,
                delivery: Delivery::Pending,
                attempts: 0,
            }),
        }
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.finished.is_some()
    }

    pub(crate) fn finish(&mut self) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.finished = Some((Instant::now(), secs));
    }

    /// What `GET /v1/jobs/{id}` answers and the webhook posts.
    pub(crate) fn status(&self, ttl: Duration) -> Value {
        let count = |pick: fn(&Item) -> bool| self.items.iter().filter(|i| pick(i)).count();
        let items: Vec<Value> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| match item {
                Item::Pending => json!({"index": index, "status": "pending"}),
                Item::Done(made) => {
                    let mut entry = json!({
                        "index": index,
                        "status": "done",
                        "engine": made.engine,
                        "size": made.body.len(),
                        "warnings": made.warnings,
                        "url": format!("/v1/jobs/{}/items/{index}", self.id),
                    });
                    if let Some(reason) = &made.fallback {
                        entry["fallback"] = json!(reason);
                    }
                    entry
                }
                Item::Failed { error, .. } => {
                    json!({"index": index, "status": "failed", "error": error})
                }
            })
            .collect();
        let mut status = json!({
            "id": self.id,
            "status": if self.is_finished() { "done" } else { "running" },
            "output": self.output,
            "total": self.items.len(),
            "succeeded": count(|i| matches!(i, Item::Done(_))),
            "failed": count(|i| matches!(i, Item::Failed { .. })),
            "created": self.created,
            "items": items,
            "url": format!("/v1/jobs/{}", self.id),
        });
        if let Some((_, secs)) = self.finished {
            status["finished"] = json!(rfc3339(secs));
            status["expires"] = json!(rfc3339(secs + ttl.as_secs()));
            status["result_url"] = json!(format!("/v1/jobs/{}/result", self.id));
        }
        if let Some(webhook) = &self.webhook {
            let delivery = match webhook.delivery {
                Delivery::Pending => "pending",
                Delivery::Delivered => "delivered",
                Delivery::Failed => "failed",
            };
            status["webhook"] = json!({"status": delivery, "attempts": webhook.attempts});
        }
        status
    }
}

/// The jobs of this process.
pub(crate) struct Jobs {
    jobs: Mutex<HashMap<String, Job>>,
    ttl: Duration,
    max: usize,
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs")
            .field("ttl", &self.ttl)
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

impl Jobs {
    pub(crate) fn new(ttl: Duration, max: usize) -> Self {
        Self {
            jobs: Mutex::default(),
            ttl,
            max,
        }
    }

    pub(crate) fn ttl(&self) -> Duration {
        self.ttl
    }

    /// Keeps `job`, unless as many jobs as allowed are kept already.
    pub(crate) fn insert(&self, job: Job) -> Result<(), ApiError> {
        let mut jobs = self.lock()?;
        self.sweep(&mut jobs);
        if jobs.len() >= self.max {
            return Err(ApiError::too_many_jobs(self.max));
        }
        jobs.insert(job.id.clone(), job);
        Ok(())
    }

    /// Runs `f` on a job that has not expired.
    pub(crate) fn with<T>(&self, id: &str, f: impl FnOnce(&mut Job) -> T) -> Result<T, ApiError> {
        let mut jobs = self.lock()?;
        self.sweep(&mut jobs);
        jobs.get_mut(id)
            .map(f)
            .ok_or_else(|| ApiError::not_found(format!("no job \"{id}\" (it may have expired)")))
    }

    pub(crate) fn remove(&self, id: &str) -> Result<bool, ApiError> {
        Ok(self.lock()?.remove(id).is_some())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<String, Job>>, ApiError> {
        self.jobs.lock().map_err(ApiError::internal)
    }

    /// Forgets finished jobs older than the time to live.
    fn sweep(&self, jobs: &mut HashMap<String, Job>) {
        jobs.retain(|_, job| {
            job.finished
                .is_none_or(|(when, _)| when.elapsed() <= self.ttl)
        });
    }
}

/// 128 bits from std's randomly keyed SipHash: with the API key off, a job's
/// id is all that guards its files, so it must not be guessable.
pub(crate) fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let keys = std::collections::hash_map::RandomState::new();
    format!(
        "{:016x}{:016x}",
        keys.hash_one((n, nanos, 0u8)),
        keys.hash_one((n, nanos, 1u8))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_long_and_distinct() {
        let a = new_id();
        let b = new_id();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn finished_jobs_expire_and_the_count_is_bounded() {
        let jobs = Jobs::new(Duration::ZERO, 1);
        jobs.insert(Job::new("a".into(), Output::Docx, 1, None))
            .unwrap();
        // A running job never expires, so the store is full.
        let full = jobs.insert(Job::new("b".into(), Output::Docx, 1, None));
        assert_eq!(full.unwrap_err().status(), StatusCode::TOO_MANY_REQUESTS);
        jobs.with("a", Job::finish).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        jobs.insert(Job::new("b".into(), Output::Docx, 1, None))
            .unwrap();
        assert!(jobs.with("a", |_| ()).unwrap_err().is_not_found());
    }
}
