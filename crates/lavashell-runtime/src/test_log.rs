// SPDX-License-Identifier: GPL-3.0-only
use log::SetLoggerError;
use std::cell::RefCell;
use std::sync::OnceLock;

thread_local! {
    static RECORDS: RefCell<Vec<(log::Level, String)>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestLogError {
    #[error("the test process has a logger that is not the recorder of the test")]
    Logger(#[source] &'static SetLoggerError),
}

struct Recorder;

impl log::Log for Recorder {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        RECORDS
            .with_borrow_mut(|records| records.push((record.level(), record.args().to_string())));
    }

    fn flush(&self) {}
}

pub(crate) fn install_recorder() -> Result<(), TestLogError> {
    static INSTALLED: OnceLock<Result<(), SetLoggerError>> = OnceLock::new();
    INSTALLED
        .get_or_init(|| {
            let installed = log::set_logger(&Recorder);
            log::set_max_level(log::LevelFilter::Trace);
            installed
        })
        .as_ref()
        .copied()
        .map_err(TestLogError::Logger)
}

pub(crate) fn recorded<T>(
    run: impl FnOnce() -> T,
) -> Result<(T, Vec<(log::Level, String)>), TestLogError> {
    install_recorder()?;
    RECORDS.with_borrow_mut(Vec::clear);
    let ran = run();
    Ok((ran, RECORDS.take()))
}
