// SPDX-License-Identifier: GPL-3.0-only
use crate::{CacheEntry, CacheStorage, CacheStore};
use lavashell_actor::{LockPoisoned, lock_unpoisoned};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error)]
#[error("storage unavailable")]
pub(crate) struct StorageUnavailable;

#[derive(Debug, thiserror::Error)]
pub(crate) enum MemoryStoreError {
    #[error("memory cache store failed")]
    Unavailable(#[source] StorageUnavailable),
    #[error(transparent)]
    LockPoisoned(#[from] LockPoisoned),
}

#[derive(Default)]
struct MemoryStoreState {
    entries: HashMap<CacheEntry, Vec<u8>>,
    fail_reads: bool,
    fail_writes: bool,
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

    pub(crate) fn raw(&self, entry: CacheEntry) -> Result<Option<Vec<u8>>, MemoryStoreError> {
        Ok(lock_unpoisoned(&self.state)?.entries.get(&entry).cloned())
    }

    pub(crate) fn set_fail_reads(&self, fail: bool) -> Result<(), MemoryStoreError> {
        lock_unpoisoned(&self.state)?.fail_reads = fail;
        Ok(())
    }

    pub(crate) fn set_fail_writes(&self, fail: bool) -> Result<(), MemoryStoreError> {
        lock_unpoisoned(&self.state)?.fail_writes = fail;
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
        if state.fail_reads {
            return Err(MemoryStoreError::Unavailable(StorageUnavailable));
        }
        Ok(state.entries.get(&entry).cloned())
    }

    fn write(&self, entry: CacheEntry, bytes: &[u8]) -> Result<(), Self::Error> {
        let mut state = lock_unpoisoned(&self.state)?;
        if state.fail_writes {
            return Err(MemoryStoreError::Unavailable(StorageUnavailable));
        }
        drop(state.entries.insert(entry, bytes.to_vec()));
        state.write_count += 1;
        Ok(())
    }
}
