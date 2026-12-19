//! Jobs kept in memory until they expire (ADR 0006).

use std::collections::HashMap;
use std::sync::Mutex;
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

/// Where a webhook goes, once its URL passed the allowlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Destination {
    pub url: String,
    /// Whether the addresses the host resolves to must be public (false
    /// when the allowlist says `*` or names the host as an IP literal).
    pub screen: bool,
}

pub(crate) struct Webhook {
    pub to: Destination,
    pub delivery: Delivery,
    pub attempts: u32,
    /// Why the last attempt failed.
    pub error: Option<String>,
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
    pub(crate) fn new(
        id: String,
        output: Output,
        items: usize,
        webhook: Option<Destination>,
    ) -> Self {
        Self {
            id,
            output,
            created: now_rfc3339(),
            finished: None,
            items: (0..items).map(|_| Item::Pending).collect(),
            webhook: webhook.map(|to| Webhook {
                to,
                delivery: Delivery::Pending,
                attempts: 0,
                error: None,
            }),
        }
    }

    /// Bytes of the results this job holds.
    fn bytes(&self) -> usize {
        self.items
            .iter()
            .map(|item| match item {
                Item::Done(made) => made.body.len(),
                Item::Pending | Item::Failed { .. } => 0,
            })
            .sum()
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
            if let Some(error) = &webhook.error {
                status["webhook"]["error"] = json!(error);
            }
        }
        status
    }
}

/// The jobs of this process, and the bytes of the results they hold.
pub(crate) struct Jobs {
    inner: Mutex<Inner>,
    ttl: Duration,
    max: usize,
    max_bytes: usize,
}

#[derive(Default)]
struct Inner {
    jobs: HashMap<String, Job>,
    /// Bytes of every `Item::Done` body kept.
    bytes: usize,
}

impl Inner {
    /// Forgets finished jobs older than `ttl`, and their bytes.
    fn sweep(&mut self, ttl: Duration) {
        let mut freed = 0;
        self.jobs.retain(|_, job| {
            let keep = job.finished.is_none_or(|(when, _)| when.elapsed() <= ttl);
            if !keep {
                freed += job.bytes();
            }
            keep
        });
        self.bytes -= freed;
    }
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs")
            .field("ttl", &self.ttl)
            .field("max", &self.max)
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

impl Jobs {
    pub(crate) fn new(ttl: Duration, max: usize, max_bytes: usize) -> Self {
        Self {
            inner: Mutex::default(),
            ttl,
            max,
            max_bytes,
        }
    }

    pub(crate) fn ttl(&self) -> Duration {
        self.ttl
    }

    /// Keeps `job`, unless as many jobs as allowed are kept already or
    /// their results fill the memory budget (429 either way).
    pub(crate) fn insert(&self, job: Job) -> Result<(), ApiError> {
        let mut inner = self.lock()?;
        inner.sweep(self.ttl);
        if inner.jobs.len() >= self.max {
            return Err(ApiError::too_many_jobs(self.max));
        }
        if inner.bytes >= self.max_bytes {
            return Err(ApiError::jobs_memory_full(self.max_bytes));
        }
        inner.jobs.insert(job.id.clone(), job);
        Ok(())
    }

    /// Records the outcome of item `index`. A result that would take the
    /// kept bytes past the budget is dropped and the item fails instead.
    /// Fails (404) when the job is gone.
    pub(crate) fn set_item(&self, id: &str, index: usize, item: Item) -> Result<(), ApiError> {
        let mut inner = self.lock()?;
        inner.sweep(self.ttl);
        let Inner { jobs, bytes } = &mut *inner;
        let job = jobs.get_mut(id).ok_or_else(|| gone(id))?;
        let Some(slot) = job.items.get_mut(index) else {
            return Err(ApiError::internal(format!("job {id} has no item {index}")));
        };
        let size = match &item {
            Item::Done(made) => made.body.len(),
            Item::Pending | Item::Failed { .. } => 0,
        };
        let item = if size > self.max_bytes.saturating_sub(*bytes) {
            let error = ApiError::jobs_memory_full(self.max_bytes);
            Item::Failed {
                status: error.status(),
                error: error.to_json(),
            }
        } else {
            *bytes += size;
            item
        };
        if let Item::Done(old) = std::mem::replace(slot, item) {
            *bytes -= old.body.len();
        }
        Ok(())
    }

    /// Runs `f` on a job that has not expired. `f` must not change its items:
    /// [`Jobs::set_item`] does, keeping count of their bytes.
    pub(crate) fn with<T>(&self, id: &str, f: impl FnOnce(&mut Job) -> T) -> Result<T, ApiError> {
        let mut inner = self.lock()?;
        inner.sweep(self.ttl);
        inner.jobs.get_mut(id).map(f).ok_or_else(|| gone(id))
    }

    pub(crate) fn remove(&self, id: &str) -> Result<bool, ApiError> {
        let mut inner = self.lock()?;
        match inner.jobs.remove(id) {
            Some(job) => {
                inner.bytes -= job.bytes();
                Ok(true)
            }
            None => Ok(false),
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Inner>, ApiError> {
        self.inner.lock().map_err(ApiError::internal)
    }

    #[cfg(test)]
    fn bytes(&self) -> usize {
        self.lock().map_or(0, |inner| inner.bytes)
    }
}

fn gone(id: &str) -> ApiError {
    ApiError::not_found(format!("no job \"{id}\" (it may have expired)"))
}

/// 128 bits from the operating system's random source: with the API key
/// off, a job's id is all that guards its files, so it must not be
/// guessable.
pub(crate) fn new_id() -> Result<String, ApiError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(ApiError::internal)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(size: usize) -> Item {
        Item::Done(Made {
            body: Bytes::from(vec![0u8; size]),
            content_type: "application/pdf",
            extension: "pdf",
            engine: "bloomcast",
            fallback: None,
            warnings: Vec::new(),
        })
    }

    fn job(id: &str, items: usize) -> Job {
        Job::new(id.into(), Output::Docx, items, None)
    }

    #[test]
    fn ids_are_long_and_distinct() {
        let a = new_id().unwrap();
        let b = new_id().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn finished_jobs_expire_and_the_count_is_bounded() {
        let jobs = Jobs::new(Duration::ZERO, 1, usize::MAX);
        jobs.insert(job("a", 1)).unwrap();
        // A running job never expires, so the store is full.
        let full = jobs.insert(job("b", 1));
        assert_eq!(full.unwrap_err().status(), StatusCode::TOO_MANY_REQUESTS);
        jobs.with("a", Job::finish).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        jobs.insert(job("b", 1)).unwrap();
        assert!(jobs.with("a", |_| ()).unwrap_err().is_not_found());
    }

    #[test]
    fn results_past_the_byte_budget_fail_their_item() {
        let jobs = Jobs::new(Duration::from_secs(60), 10, 100);
        jobs.insert(job("a", 3)).unwrap();
        jobs.set_item("a", 0, done(60)).unwrap();
        // 60 + 50 > 100: the item fails, the bytes are not kept.
        jobs.set_item("a", 1, done(50)).unwrap();
        jobs.set_item("a", 2, done(40)).unwrap();
        assert_eq!(jobs.bytes(), 100);
        let status = jobs.with("a", |job| job.status(Duration::ZERO)).unwrap();
        assert_eq!(status["succeeded"], 2);
        assert_eq!(status["items"][1]["status"], "failed");
        assert_eq!(status["items"][1]["error"]["code"], "JOBS_MEMORY_FULL");
        // Full: a new job is refused.
        let refused = jobs.insert(job("b", 1)).unwrap_err();
        assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(refused.to_json()["code"], "JOBS_MEMORY_FULL");
        // Deleting a job frees its bytes.
        assert!(jobs.remove("a").unwrap());
        assert_eq!(jobs.bytes(), 0);
        jobs.insert(job("b", 1)).unwrap();
        assert!(
            jobs.set_item("gone", 0, done(1))
                .unwrap_err()
                .is_not_found()
        );
    }

    #[test]
    fn swept_jobs_free_their_bytes() {
        let jobs = Jobs::new(Duration::ZERO, 10, 100);
        jobs.insert(job("a", 1)).unwrap();
        jobs.set_item("a", 0, done(100)).unwrap();
        assert_eq!(jobs.bytes(), 100);
        jobs.with("a", Job::finish).unwrap();
        std::thread::sleep(Duration::from_millis(2));
        jobs.insert(job("b", 1)).unwrap();
        assert_eq!(jobs.bytes(), 0);
    }
}
