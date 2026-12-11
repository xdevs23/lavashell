// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{LockPoisoned, lock_unpoisoned};
use lavashell_platform::{CacheEntry, CacheStorage, CacheStore};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error)]
pub(crate) enum MemoryStoreError {
    #[error("memory cache store unavailable")]
    Unavailable,
    #[error(transparent)]
    LockPoisoned(#[from] LockPoisoned),
}

#[derive(Default)]
struct MemoryStoreState {
    entries: HashMap<CacheEntry, Vec<u8>>,
    blocked: bool,
    write_count: usize,
}

#[derive(Default)]
pub(crate) struct MemoryCacheStore {
    state: Mutex<MemoryStoreState>,
}

impl MemoryCacheStore {
    pub(crate) fn shared() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub(crate) fn storage(self: &Arc<Self>) -> CacheStorage {
        CacheStorage::new(Arc::clone(self))
    }

    pub(crate) fn set_raw(
        &self,
        entry: CacheEntry,
        bytes: Vec<u8>,
    ) -> Result<(), MemoryStoreError> {
        drop(lock_unpoisoned(&self.state)?.entries.insert(entry, bytes));
        Ok(())
    }

    pub(crate) fn set_blocked(&self, blocked: bool) -> Result<(), MemoryStoreError> {
        lock_unpoisoned(&self.state)?.blocked = blocked;
        Ok(())
    }

    pub(crate) fn write_count(&self) -> Result<usize, MemoryStoreError> {
        Ok(lock_unpoisoned(&self.state)?.write_count)
    }
}

impl CacheStore for MemoryCacheStore {
    type Error = MemoryStoreError;

    fn read(&self, entry: CacheEntry) -> Result<Option<Vec<u8>>, Self::Error> {
        let state = lock_unpoisoned(&self.state)?;
        if state.blocked {
            return Err(MemoryStoreError::Unavailable);
        }
        Ok(state.entries.get(&entry).cloned())
    }

    fn write(&self, entry: CacheEntry, bytes: &[u8]) -> Result<(), Self::Error> {
        let mut state = lock_unpoisoned(&self.state)?;
        if state.blocked {
            return Err(MemoryStoreError::Unavailable);
        }
        drop(state.entries.insert(entry, bytes.to_vec()));
        state.write_count += 1;
        Ok(())
    }
}
