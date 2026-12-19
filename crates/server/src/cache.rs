//! Compiled templates kept in memory, least recently used out first, keyed
//! by the template's SHA-256 and the options compiling depends on, with the
//! sub-templates each was compiled with (name, SHA-256) so the caller can
//! tell whether it is still current.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use bloomcast_core::CompiledTemplate;

/// Template bytes kept at most (a compiled template holds its package).
const MAX_BYTES: usize = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    pub sha256: String,
    pub locale: String,
    pub strip_comments: bool,
}

/// Sub-templates a compiled template holds: `(name, sha256)`.
pub(crate) type Used = Vec<(String, String)>;

#[derive(Debug)]
struct Entry {
    compiled: Arc<CompiledTemplate>,
    used: Used,
}

#[derive(Debug, Default)]
pub(crate) struct Cache {
    entries: HashMap<Key, Entry>,
    /// Least recently used first.
    order: VecDeque<Key>,
    bytes: usize,
}

impl Cache {
    pub(crate) fn get(&mut self, key: &Key) -> Option<(Arc<CompiledTemplate>, Used)> {
        let entry = self.entries.get(key)?;
        let found = (Arc::clone(&entry.compiled), entry.used.clone());
        self.touch(key);
        Some(found)
    }

    pub(crate) fn insert(&mut self, key: Key, compiled: Arc<CompiledTemplate>, used: Used) {
        let size = compiled.template.len();
        if size > MAX_BYTES {
            return;
        }
        if let Some(old) = self.entries.insert(key.clone(), Entry { compiled, used }) {
            self.bytes -= old.compiled.template.len();
            self.touch(&key);
        } else {
            self.order.push_back(key);
        }
        self.bytes += size;
        while self.bytes > MAX_BYTES || self.entries.len() > MAX_ENTRIES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(gone) = self.entries.remove(&oldest) {
                self.bytes -= gone.compiled.template.len();
            }
        }
    }

    fn touch(&mut self, key: &Key) {
        if let Some(at) = self.order.iter().position(|k| k == key)
            && let Some(k) = self.order.remove(at)
        {
            self.order.push_back(k);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compiled(size: usize) -> Arc<CompiledTemplate> {
        Arc::new(CompiledTemplate {
            engine_version: String::new(),
            kind: Default::default(),
            template: vec![0; size],
            parts: Vec::new(),
            diagnostics: Vec::new(),
            partials: Vec::new(),
            sheets: Vec::new(),
        })
    }

    fn key(n: usize) -> Key {
        Key {
            sha256: n.to_string(),
            locale: "vi-VN".to_string(),
            strip_comments: true,
        }
    }

    #[test]
    fn least_recently_used_goes_first() {
        let mut cache = Cache::default();
        for n in 0..MAX_ENTRIES {
            cache.insert(key(n), compiled(1), Vec::new());
        }
        assert!(cache.get(&key(0)).is_some()); // 0 is now the newest
        cache.insert(key(MAX_ENTRIES), compiled(1), Vec::new());
        assert_eq!(cache.len(), MAX_ENTRIES);
        assert!(cache.get(&key(0)).is_some());
        assert!(cache.get(&key(1)).is_none());
    }

    #[test]
    fn bytes_are_bounded() {
        let mut cache = Cache::default();
        let big = MAX_BYTES / 2 + 1;
        cache.insert(key(1), compiled(big), Vec::new());
        cache.insert(key(2), compiled(big), Vec::new());
        assert!(cache.get(&key(1)).is_none());
        assert!(cache.get(&key(2)).is_some());
        assert_eq!(cache.bytes, big);
        cache.insert(key(3), compiled(MAX_BYTES + 1), Vec::new());
        assert!(cache.get(&key(3)).is_none());
    }
}
