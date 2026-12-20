use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use futures::FutureExt;
use futures::future::{BoxFuture, Shared};
use instant::Instant;
use parking_lot::Mutex;
use smol_str::SmolStr;

/// Executables resolvable from a given PATH. Entries live briefly because the directories can
/// change, but long enough to collapse the burst of identical lookups when many sessions are
/// restored at once.
pub(super) static EXECUTABLES: LazyLock<SharedLookupCache<ExecutablesKey, HashSet<SmolStr>>> =
    LazyLock::new(|| SharedLookupCache::new(Duration::from_secs(30)));

/// Function and builtin names reported by a fresh, profile-less shell process. These only change
/// when modules are installed, so they can be reused for longer.
pub(super) static FUNCTIONS_AND_BUILTINS: LazyLock<
    SharedLookupCache<ShellProcessKey, FunctionsAndBuiltins>,
> = LazyLock::new(|| SharedLookupCache::new(Duration::from_secs(10 * 60)));

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ExecutablesKey {
    pub path: String,
    pub pathext: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct ShellProcessKey {
    pub shell_path: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct FunctionsAndBuiltins {
    pub function_names: HashSet<SmolStr>,
    pub builtin_names: HashSet<SmolStr>,
}

/// A failed lookup resolves to `None` and is evicted on the next access so it can be retried.
pub(super) type SharedLookup<V> = Shared<BoxFuture<'static, Option<Arc<V>>>>;

/// Process-wide cache of lookups whose result depends only on the key, so sessions sharing a key
/// share one in-flight or completed lookup instead of each running their own.
pub(super) struct SharedLookupCache<K, V> {
    ttl: Duration,
    entries: Mutex<HashMap<K, (Instant, SharedLookup<V>)>>,
}

impl<K, V> SharedLookupCache<K, V>
where
    K: Eq + Hash,
    V: Send + Sync + 'static,
{
    pub(super) fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Returns the cached lookup for `key`, starting `load` if there is no live entry.
    pub(super) fn get_or_load(
        &self,
        key: K,
        load: impl FnOnce() -> BoxFuture<'static, Option<V>>,
    ) -> SharedLookup<V> {
        let now = Instant::now();
        let mut entries = self.entries.lock();
        entries.retain(|_, (created_at, lookup)| {
            now.duration_since(*created_at) < self.ttl && !matches!(lookup.peek(), Some(None))
        });
        entries
            .entry(key)
            .or_insert_with(|| {
                (
                    now,
                    load().map(|value| value.map(Arc::new)).boxed().shared(),
                )
            })
            .1
            .clone()
    }
}

#[cfg(test)]
#[path = "command_name_cache_tests.rs"]
mod tests;
