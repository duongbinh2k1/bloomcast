//! Independent pieces of work spread over a few scoped threads.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use typst_layout::PagedDocument;

use crate::{Error, FontSet};

/// `work` applied to each item on up to `threads` threads at once, the
/// results in the items' order. Each thread takes the next item until none
/// is left, so a thread done with a short item takes another. A panic in
/// `work` goes on up, as it would on one thread.
pub(crate) fn map<T, R, F>(items: &[T], threads: usize, work: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(&T) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(i) else {
                return done;
            };
            done.push((i, work(item)));
        }
    };
    let mut results: Vec<(usize, R)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads.min(items.len()))
            .map(|_| scope.spawn(worker))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            .collect()
    });
    // Every index was taken by exactly one thread.
    results.sort_by_key(|(i, _)| *i);
    results.into_iter().map(|(_, r)| r).collect()
}

/// Lays out each Typst source with the files they use (pictures, by
/// virtual path), on up to `threads` threads at once.
pub(crate) fn typeset_all<S: AsRef<str> + Sync>(
    sources: &[S],
    fonts: &Arc<FontSet>,
    files: &BTreeMap<String, Vec<u8>>,
    threads: usize,
) -> Result<Vec<PagedDocument>, Error> {
    map(sources, threads, |source| {
        crate::typeset(source.as_ref(), fonts, files)
    })
    .into_iter()
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_keep_the_items_order() {
        let items: Vec<u64> = (0..100).collect();
        for threads in [1, 3, 8, 200] {
            let squares = map(&items, threads, |n| n * n);
            assert_eq!(squares, items.iter().map(|n| n * n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn no_items_and_no_threads_give_nothing() {
        let none: Vec<u8> = Vec::new();
        assert!(map(&none, 4, |n| *n).is_empty());
        assert!(map(&[1, 2], 0, |n| *n).is_empty());
    }

    #[test]
    #[should_panic(expected = "boom")]
    fn a_panic_goes_on_up() {
        map(&[1, 2, 3], 2, |n| {
            assert!(*n != 2, "boom");
            *n
        });
    }
}
