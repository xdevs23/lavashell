// SPDX-License-Identifier: GPL-3.0-only
use super::{TestResult, app};
use crate::{Error, HostScript, ScriptedSetup, TestPlatform};
use lavashell_core::prelude::Density;
use lavashell_runtime::{RunError, run};
use lavashell_test_platform_stand_ins::NoBackend;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

#[test]
fn a_run_that_ends_on_its_own_meets_the_expected_end() -> TestResult {
    let ended = Rc::new(Cell::new(false));
    let ending = Rc::clone(&ended);
    let mut app = app(|_| {})?.exit_when(move || ended.get());
    app.on_message(move |()| ending.set(true)).send(())?;
    let script = HostScript::new(Density::ONE).expect_run_end();
    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<NoBackend>>(app, crate::registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    ran?;
    assert!(frames?.frames().is_empty());
    Ok(())
}

#[test]
fn a_run_that_rests_with_its_window_open_fails_the_expected_end() -> TestResult {
    let app = app(|_| {})?;
    let script = HostScript::new(Density::ONE).expect_run_end();
    let (ran, _frames) = script.serve(|host| {
        run::<TestPlatform<NoBackend>>(app, crate::registered_store(), |registered| ScriptedSetup {
            host,
            registered,
        })
    });
    assert!(matches!(
        ran,
        Err(RunError::Platform(Error::RunNotEnded {
            time: Duration::ZERO
        }))
    ));
    Ok(())
}
