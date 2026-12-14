//! Counters behind `GET /v1/stats`: PDFs made per backend, and every time
//! `engine=auto` passed a backend over, counted per feature it could not lay
//! out (the W201 names). They show which gaps of the fast path matter most
//! on real traffic (ADR 0007). Kept in memory since the server started.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Instant;

use bloomcast_convert::Skipped;
use serde_json::{Value, json};

#[derive(Debug)]
pub(crate) struct Stats {
    started: Instant,
    counts: Mutex<Counts>,
}

#[derive(Debug, Default)]
struct Counts {
    /// PDFs made, per backend.
    pdf: BTreeMap<&'static str, u64>,
    /// PDF conversions that failed on every backend tried.
    pdf_failed: u64,
    /// Per backend passed over.
    fallbacks: BTreeMap<&'static str, Fallbacks>,
}

#[derive(Debug, Default)]
struct Fallbacks {
    total: u64,
    features: BTreeMap<&'static str, u64>,
    /// Passed over for another reason than a feature (time limit, error).
    errors: u64,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            started: Instant::now(),
            counts: Mutex::default(),
        }
    }
}

impl Stats {
    /// A PDF made by `backend` after passing over `skipped`.
    pub(crate) fn converted(&self, backend: &'static str, skipped: &[Skipped]) {
        let mut counts = self.lock();
        *counts.pdf.entry(backend).or_default() += 1;
        for skip in skipped {
            let entry = counts.fallbacks.entry(skip.backend).or_default();
            entry.total += 1;
            if skip.features.is_empty() {
                entry.errors += 1;
            }
            for feature in &skip.features {
                *entry.features.entry(feature).or_default() += 1;
            }
        }
    }

    /// A PDF no backend could make.
    pub(crate) fn failed(&self) {
        self.lock().pdf_failed += 1;
    }

    pub(crate) fn to_json(&self) -> Value {
        let counts = self.lock();
        let fallbacks: serde_json::Map<String, Value> = counts
            .fallbacks
            .iter()
            .map(|(backend, f)| {
                let value = json!({
                    "total": f.total,
                    "features": f.features,
                    "errors": f.errors,
                });
                ((*backend).to_string(), value)
            })
            .collect();
        json!({
            "uptime_secs": self.started.elapsed().as_secs(),
            "pdf": counts.pdf,
            "pdf_failed": counts.pdf_failed,
            "fallbacks": fallbacks,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Counts> {
        // A panic while counting leaves the numbers usable.
        self.counts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_pdfs_and_fallbacks_per_feature() {
        let stats = Stats::default();
        let skipped = |features: Vec<&'static str>| Skipped {
            backend: "typst",
            features,
        };
        stats.converted("typst", &[]);
        stats.converted("libreoffice", &[skipped(vec!["frames", "xlsx"])]);
        stats.converted("libreoffice", &[skipped(vec!["frames"])]);
        stats.converted("libreoffice", &[skipped(Vec::new())]);
        stats.failed();
        let json = stats.to_json();
        assert_eq!(json["pdf"], json!({"typst": 1, "libreoffice": 3}));
        assert_eq!(json["pdf_failed"], 1);
        assert_eq!(
            json["fallbacks"],
            json!({"typst": {"total": 3, "features": {"frames": 2, "xlsx": 1}, "errors": 1}})
        );
    }
}
