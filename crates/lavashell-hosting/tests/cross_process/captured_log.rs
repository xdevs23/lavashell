// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::lock_ignoring_poison;
use log::{LevelFilter, Log, Metadata, Record};
use std::sync::{Mutex, Once};
use std::thread::{self, ThreadId};

struct CapturedWarnings(Mutex<Vec<(ThreadId, String)>>);

static WARNINGS: CapturedWarnings = CapturedWarnings(Mutex::new(Vec::new()));
static INSTALLED: Once = Once::new();

impl Log for CapturedWarnings {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= LevelFilter::Warn
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            lock_ignoring_poison(&self.0).push((thread::current().id(), record.args().to_string()));
        }
    }

    fn flush(&self) {}
}

pub fn capture_warnings() {
    INSTALLED.call_once(|| {
        assert!(log::set_logger(&WARNINGS).is_ok());
        log::set_max_level(LevelFilter::Warn);
    });
}

pub fn warned_on_this_thread(warning: &str) -> bool {
    let this_thread = thread::current().id();
    lock_ignoring_poison(&WARNINGS.0)
        .iter()
        .any(|(thread, logged)| *thread == this_thread && logged == warning)
}
