//! Single-flight loading: concurrent callers asking for one key share one
//! load instead of each running it.
//!
//! A cache in front of a slow read still lets a burst of callers that all
//! miss at once run that read once each. [`SingleFlight::run`] hands the first
//! caller's load to every caller that asks for the same key while it is in
//! progress. It is not a cache: the entry is dropped as soon as the load has
//! an answer, so the next call loads again (and is answered by whatever cache
//! the load reads through).

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::OnceCell;

/// The loads in progress, one shared answer per key.
#[derive(Debug)]
pub struct SingleFlight<K, V> {
    inflight: Mutex<HashMap<K, Arc<OnceCell<V>>>>,
}

impl<K, V> Default for SingleFlight<K, V> {
    fn default() -> Self {
        Self {
            inflight: Mutex::new(HashMap::new()),
        }
    }
}

impl<K, V> SingleFlight<K, V>
where
    K: Eq + Hash + Clone + Send + Sync,
    V: Clone + Send + Sync,
{
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<K, Arc<OnceCell<V>>>> {
        self.inflight.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // Why: `OnceCell` hands a cancelled caller's load to a waiting caller,
    // so dropping the caller that started a load never strands the others.
    pub async fn run<F, Fut>(&self, key: K, load: F) -> V
    where
        F: FnOnce() -> Fut + Send,
        Fut: Future<Output = V> + Send,
    {
        let cell = Arc::clone(self.lock().entry(key.clone()).or_default());
        let value = cell.get_or_init(load).await.clone();
        self.finish(&key, &cell);
        value
    }

    fn finish(&self, key: &K, cell: &Arc<OnceCell<V>>) {
        let mut inflight = self.lock();
        if inflight
            .get(key)
            .is_some_and(|current| Arc::ptr_eq(current, cell))
        {
            inflight.remove(key);
        }
    }

    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.lock().len()
    }
}
