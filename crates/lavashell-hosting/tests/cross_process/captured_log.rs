// SPDX-License-Identifier: GPL-3.0-only
use crate::TestError;
use log::{LevelFilter, Log, Metadata, Record, SetLoggerError};
use std::cell::RefCell;
use std::sync::OnceLock;

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Recorder;

impl Log for Recorder {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.level() <= LevelFilter::Warn
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            WARNINGS.with_borrow_mut(|warnings| warnings.push(record.args().to_string()));
        }
    }

    fn flush(&self) {}
}

pub fn capture_warnings() -> Result<(), TestError> {
    static INSTALLED: OnceLock<Result<(), SetLoggerError>> = OnceLock::new();
    INSTALLED
        .get_or_init(|| {
            log::set_logger(&Recorder)?;
            log::set_max_level(LevelFilter::Warn);
            Ok(())
        })
        .as_ref()
        .copied()
        .map_err(TestError::Logger)?;
    WARNINGS.with_borrow_mut(Vec::clear);
    Ok(())
}

pub fn warned_on_this_thread(warning: &str) -> bool {
    WARNINGS.with_borrow(|warnings| warnings.iter().any(|logged| logged == warning))
}
