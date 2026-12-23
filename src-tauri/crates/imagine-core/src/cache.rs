//! Byte-bounded, process-local LRU. Only callers for the same key wait for
//! initialization. Disk I/O, decoding and rendering never hold the LRU lock.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

type Slot<T> = Arc<OnceLock<Result<(Arc<T>, usize), String>>>;

pub(crate) struct Cache<T> {
    entries: Mutex<VecDeque<(String, Slot<T>)>>,
    max_entries: usize,
}

impl<T> Cache<T> {
    pub const fn new(max_entries: usize) -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            max_entries,
        }
    }

    pub fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(_, slot)| slot.get().is_none() && Arc::strong_count(slot) > 1);
    }

    pub fn get(&self, key: &str) -> Option<Arc<T>> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let pos = entries.iter().position(|(k, _)| k == key)?;
        let value = Arc::clone(&entries[pos].1.get()?.as_ref().ok()?.0);
        let entry = entries.remove(pos)?;
        entries.push_front(entry);
        Some(value)
    }

    pub fn load(
        &self,
        key: &str,
        budget: usize,
        init: impl FnOnce() -> Result<(T, usize), String>,
    ) -> Result<Arc<T>, String> {
        let slot = {
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let entry = entries
                .iter()
                .position(|(k, _)| k == key)
                .and_then(|i| entries.remove(i))
                .unwrap_or_else(|| (key.to_owned(), Arc::new(OnceLock::new())));
            let slot = Arc::clone(&entry.1);
            entries.push_front(entry);
            slot
        };
        let value = slot.get_or_init(|| init().map(|(v, cost)| (Arc::new(v), cost)));
        let mut remaining = budget;
        let mut count = 0;
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|(_, item)| match item.get() {
            // A panic in an initializer leaves its slot retryable.
            None => Arc::strong_count(item) > 1,
            Some(Ok((_, cost))) if *cost <= remaining && count < self.max_entries => {
                remaining -= *cost;
                count += 1;
                true
            }
            _ => false, // failures and oversized objects are never retained
        });
        value
            .as_ref()
            .map(|(v, _)| Arc::clone(v))
            .map_err(Clone::clone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shares_initialization_retries_errors_and_evicts_by_bytes() {
        let cache = Cache::new(4);
        let gate = std::sync::Barrier::new(8);
        let count = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    gate.wait();
                    cache
                        .load("a", 10, || {
                            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            Ok((1, 8))
                        })
                        .unwrap();
                });
            }
        });
        assert_eq!(count.into_inner(), 1);
        assert!(cache.load("b", 10, || Err("retry".into())).is_err());
        cache.load("b", 10, || Ok((2, 4))).unwrap();
        assert_eq!(*cache.load("a", 10, || Ok((3, 8))).unwrap(), 3);
        cache.load("large", 10, || Ok((4, 20))).unwrap();
        assert_eq!(*cache.load("large", 10, || Ok((5, 20))).unwrap(), 5);
        assert_eq!(*cache.load("a", 10, || unreachable!()).unwrap(), 3);
    }
}
