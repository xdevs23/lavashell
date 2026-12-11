// SPDX-License-Identifier: GPL-3.0-only
use crate::app::App;
use crate::run::run;
use crate::test_error::{TestError, TestResult};
use crate::test_host::{Scenario, StandIn, closed, host};
use crate::test_renderer::TestBackend;
use crate::window::Window;
use lavashell_actor::{LockPoisoned, lock_unpoisoned};
use lavashell_platform::{CacheEntry, CacheStorage, CacheStore};
use lavashell_store::Store;
use lavashell_test_fixtures::issued_surface_id;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, mpsc};

#[derive(Default)]
struct MemoryCacheStore {
    entries: Mutex<HashMap<CacheEntry, Vec<u8>>>,
}

impl CacheStore for MemoryCacheStore {
    type Error = LockPoisoned;

    fn read(&self, entry: CacheEntry) -> Result<Option<Vec<u8>>, Self::Error> {
        Ok(lock_unpoisoned(&self.entries)?.get(&entry).cloned())
    }

    fn write(&self, entry: CacheEntry, bytes: &[u8]) -> Result<(), Self::Error> {
        drop(lock_unpoisoned(&self.entries)?.insert(entry, bytes.to_vec()));
        Ok(())
    }
}

fn run_noticing_cache_store(app: App) -> TestResult<Option<CacheStorage>> {
    let window_surface = issued_surface_id(0)?;
    let (sent, received) = mpsc::channel();
    let (log, logged_requests) = mpsc::channel();
    let scenario = Scenario::Scripted {
        backend: Some(TestBackend::noticing_cache_store(sent)),
        host: host([]),
        offered: BTreeSet::new(),
        script: Box::new(move |wire| {
            wire.event(closed(window_surface))?;
            wire.finish()
        }),
        log,
    };
    let mut scenario = Some(scenario);
    run::<StandIn>(app, Store::default(), |registered| {
        drop(registered);
        scenario.take().unwrap_or(Scenario::Unreachable)
    })?;
    drop(logged_requests);
    Ok(received.recv()?)
}

#[test]
fn an_app_cache_store_reaches_the_renderer_setup_and_reads_and_writes_entries() -> TestResult {
    let store = Arc::new(MemoryCacheStore::default());
    let initial = CacheStorage::new(Arc::clone(&store));
    initial
        .slot(CacheEntry::PipelineCache)
        .replace(b"prior-pipelines")?;

    let mut app = App::new()
        .facts(lavashell_test_fixtures::facts())
        .cache_store(Arc::clone(&store));
    app.window(Window::new("window", "test.app"), |_ui| {})?;

    let storage = run_noticing_cache_store(app)?
        .ok_or(TestError::Missing("cache storage on renderer setup"))?;
    assert_eq!(
        storage.slot(CacheEntry::PipelineCache).read()?,
        Some(b"prior-pipelines".to_vec())
    );
    storage
        .slot(CacheEntry::PipelineCache)
        .replace(b"updated-pipelines")?;
    storage
        .slot(CacheEntry::ShaderCalibration)
        .replace(b"measured-calibration")?;

    let persisted = CacheStorage::new(store);
    assert_eq!(
        persisted.slot(CacheEntry::PipelineCache).read()?,
        Some(b"updated-pipelines".to_vec())
    );
    assert_eq!(
        persisted.slot(CacheEntry::ShaderCalibration).read()?,
        Some(b"measured-calibration".to_vec())
    );
    Ok(())
}

#[test]
fn an_app_without_a_cache_store_gives_the_renderer_setup_none() -> TestResult {
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    app.window(Window::new("window", "test.app"), |_ui| {})?;
    assert!(run_noticing_cache_store(app)?.is_none());
    Ok(())
}
