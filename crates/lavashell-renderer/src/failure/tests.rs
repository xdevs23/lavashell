// SPDX-License-Identifier: GPL-3.0-only
use super::{DrawFailure, Failures};
use crate::error::Error;
use crate::test_error::TestError;
use lavashell_draw::{DrawError, ScalarError};
use lavashell_effect_quality::EffectId;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::{cell::RefCell, sync::OnceLock};

thread_local! {
    static RECORDS: RefCell<Vec<(log::Level, String)>> = const { RefCell::new(Vec::new()) };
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

fn recorded(run: impl FnOnce()) -> Result<Vec<(log::Level, String)>, TestError> {
    static INSTALLED: OnceLock<Result<(), log::SetLoggerError>> = OnceLock::new();
    INSTALLED
        .get_or_init(|| {
            let installed = log::set_logger(&Recorder);
            log::set_max_level(log::LevelFilter::Trace);
            installed
        })
        .as_ref()
        .copied()
        .map_err(TestError::Logger)?;
    RECORDS.with_borrow_mut(Vec::clear);
    run();
    Ok(RECORDS.take())
}

#[test]
fn a_failure_is_logged_as_a_warning_whenever_its_count_doubles() -> Result<(), TestError> {
    let failures = Failures::default();
    let logged = (1..=9)
        .map(|_| {
            recorded(|| failures.record(DrawFailure::StreamStale)).map(|records| records.len())
        })
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(logged, [1, 1, 0, 1, 0, 0, 0, 1, 0]);

    let records = recorded(|| {
        failures.record_caused(
            DrawFailure::ImageSize,
            &std::io::Error::other("a 4x4 image"),
        );
    })?;
    let [(level, message)] = records.as_slice() else {
        return Err(TestError::Unexpected("one log record"));
    };
    assert_eq!(*level, log::Level::Warn);
    assert!(message.contains("a 4x4 image"));
    Ok(())
}

#[test]
fn a_logged_cause_names_every_source_below_it() -> Result<(), TestError> {
    let source = DrawError::Scalar(ScalarError::NotFinite(f64::NAN));
    let cause = Error::Plan(DrawError::Scalar(ScalarError::NotFinite(f64::NAN)));
    let records = recorded(|| Failures::default().record_caused(DrawFailure::ImageSize, &cause))?;
    let [(_level_not_under_test, message)] = records.as_slice() else {
        return Err(TestError::Unexpected("one log record"));
    };
    assert!(message.contains(&format!("{cause}: {source}")));
    Ok(())
}

#[test]
fn a_logged_failure_ends_on_the_next_step_of_its_renderer_cause_or_else_its_own()
-> Result<(), TestError> {
    let failures = Failures::default();
    let other_cause = std::io::Error::other("unreadable");
    let records = recorded(|| {
        failures.record(DrawFailure::StreamStale);
        failures.record_caused(
            DrawFailure::NumberRange,
            &Error::DuplicateEffect(EffectId(1)),
        );
        failures.record_caused(DrawFailure::ImageIds, &other_cause);
    })?;
    let [
        (_level_outside_this_test, uncaused),
        (_level_outside_this_test_too, renderer_caused),
        (_level_also_outside_this_test, other_caused),
    ] = records.as_slice()
    else {
        return Err(TestError::Unexpected("three log records"));
    };
    let ends_on = |message: &str, step: NextStep| message.ends_with(&format!(". {step}"));
    assert!(
        ends_on(uncaused, DrawFailure::StreamStale.next_step()),
        "{uncaused}"
    );
    assert!(
        ends_on(
            renderer_caused,
            Error::DuplicateEffect(EffectId(1)).next_step()
        ),
        "{renderer_caused}"
    );
    assert!(
        ends_on(other_caused, DrawFailure::ImageIds.next_step()),
        "{other_caused}"
    );
    Ok(())
}
