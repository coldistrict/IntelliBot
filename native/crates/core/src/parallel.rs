use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::db::lock;
use crate::{Error, Result};

pub const MAX_PARALLEL_MODEL_CALLS: usize = 6;

/// Apply `work` to every item and return the results in the original order.
///
/// The first error is returned once the calls already in flight have been recorded. Items
/// that have not started by then are skipped.
pub fn map<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Result<R> + Sync) -> Result<Vec<R>> {
    let next = AtomicUsize::new(0);
    let error: Mutex<Option<Error>> = Mutex::new(None);
    let results: Mutex<Vec<Option<R>>> = Mutex::new(items.iter().map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..items.len().min(MAX_PARALLEL_MODEL_CALLS) {
            scope.spawn(|| {
                while let Some((index, item)) = {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    items.get(index).map(|item| (index, item))
                } {
                    if lock(&error).is_some() {
                        return;
                    }
                    match work(item) {
                        Ok(result) => lock(&results)[index] = Some(result),
                        Err(problem) => {
                            lock(&error).get_or_insert(problem);
                        }
                    }
                }
            });
        }
    });
    if let Some(problem) = lock(&error).take() {
        return Err(problem);
    }
    let results = results.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(results.into_iter().map(|result| result.expect("every item finished")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn results_keep_their_order_and_at_most_six_run_at_once() {
        let running = AtomicUsize::new(0);
        let most = AtomicUsize::new(0);
        let items: Vec<u64> = (0..20).collect();
        let results = map(&items, |item| {
            most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            // The first ones wait for each other, however slowly a busy Mac starts them.
            let start = Instant::now();
            while most.load(Ordering::SeqCst) < MAX_PARALLEL_MODEL_CALLS && start.elapsed().as_secs() < 5 {
                std::thread::yield_now();
            }
            std::thread::sleep(Duration::from_millis(20 - item));
            running.fetch_sub(1, Ordering::SeqCst);
            Ok(item * 2)
        });
        assert_eq!(results.unwrap(), items.iter().map(|item| item * 2).collect::<Vec<_>>());
        assert_eq!(most.load(Ordering::SeqCst), MAX_PARALLEL_MODEL_CALLS);
    }

    #[test]
    fn the_first_error_stops_items_that_have_not_started() {
        let started = AtomicUsize::new(0);
        // Without the stop they take over eight seconds, far longer than a busy Mac needs for the error.
        let items: Vec<usize> = (0..5000).collect();
        let result = map(&items, |item| {
            started.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(10));
            if *item == 0 { Err(Error::Budget("limit".into())) } else { Ok(()) }
        });
        assert!(matches!(result, Err(Error::Budget(_))));
        assert!(started.load(Ordering::SeqCst) < items.len());
    }
}
