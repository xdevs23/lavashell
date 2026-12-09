// SPDX-License-Identifier: GPL-3.0-only
use super::{APP_ID, BLUE, SIXTY_HERTZ, TestError, TestResult, app};
use crate::{Error, HostBackend, HostScript, ScriptedSetup, TestPlatform, app_wakes};
use lavashell_core::prelude::{Color, Density, DpExt, Modifier};
use lavashell_core::reactive::State;
use lavashell_draw::WorkingImage;
use lavashell_runtime::{App, RunError, run};
use std::io;

const GRAY: Color = Color::rgb(0x0080_8080);
const DRAWN_AT: (u32, u32) = (5, 5);

fn shows_blue(pixels: &WorkingImage) -> bool {
    let (x, y) = DRAWN_AT;
    let [red, green, blue] = pixels.pixel(x, y).color_channels();
    blue > red && blue > green
}

fn painting_app(painted: &State<bool>) -> Result<App, TestError> {
    let reading = painted.clone();
    Ok(app(move |ui| {
        let color = if reading.get() { BLUE } else { GRAY };
        ui.spacer(100.dp(), 100.dp(), Modifier::new().background(color));
    })?)
}

fn play(app: App, script: HostScript) -> Result<Vec<bool>, TestError> {
    let (ran, frames) = script.serve(|host| {
        run::<TestPlatform<HostBackend>>(app, crate::registered_store(), |registered| {
            ScriptedSetup { host, registered }
        })
    });
    ran?;
    (frames?.frames().iter())
        .map(|frame| Ok(shows_blue(&frame.decode()?)))
        .collect()
}

#[test]
fn a_script_action_runs_between_the_steps_around_it_and_the_change_it_makes_is_shown() -> TestResult
{
    let painted = State::new(false);
    let mut app = painting_app(&painted)?;
    let paint = app.on_message(move |()| painted.set(true));
    let (waking, wakes) = app_wakes();
    drop(waking);
    let script = HostScript::new(Density::ONE)
        .record_until_rest(SIXTY_HERTZ)
        .perform(move || paint.send(()).map_err(io::Error::other))
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, shows_blue);
    assert_eq!(play(app, script)?, [false, true]);
    Ok(())
}

#[test]
fn a_script_waiting_for_the_app_fails_once_every_sender_that_wakes_it_is_dropped() -> TestResult {
    let app = painting_app(&State::new(false))?;
    let (waking, wakes) = app_wakes();
    drop(waking);
    let script =
        HostScript::new(Density::ONE).record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, shows_blue);
    assert!(matches!(
        play(app, script),
        Err(TestError::Run(RunError::Platform(Error::AppWakesGone(_))))
    ));
    Ok(())
}

#[test]
fn a_script_waiting_for_the_app_fails_when_wakes_end_without_showing_the_frame() -> TestResult {
    let app = painting_app(&State::new(false))?;
    let (waking, wakes) = app_wakes();
    waking.end();
    let script =
        HostScript::new(Density::ONE).record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, shows_blue);
    assert!(matches!(
        play(app, script),
        Err(TestError::Run(RunError::Platform(
            Error::ConditionNotShown { .. }
        )))
    ));
    drop(waking);
    Ok(())
}

#[test]
fn ended_wakes_remain_ended_across_later_waits() -> TestResult {
    let app = painting_app(&State::new(false))?;
    let (waking, wakes) = app_wakes();
    waking.end();
    let script = HostScript::new(Density::ONE)
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, |pixels| !shows_blue(pixels))
        .record_until_shown(APP_ID, &wakes, SIXTY_HERTZ, shows_blue);
    assert!(matches!(
        play(app, script),
        Err(TestError::Run(RunError::Platform(
            Error::ConditionNotShown { .. }
        )))
    ));
    drop(waking);
    Ok(())
}

#[test]
fn a_failed_script_action_ends_the_run_with_the_error_it_returned() -> TestResult {
    let app = painting_app(&State::new(false))?;
    let script = HostScript::new(Density::ONE)
        .perform(|| Err(io::Error::from(io::ErrorKind::BrokenPipe)))
        .record_until_rest(SIXTY_HERTZ);
    assert!(matches!(
        play(app, script),
        Err(TestError::Run(RunError::Platform(Error::Perform(error))))
            if error.kind() == io::ErrorKind::BrokenPipe
    ));
    Ok(())
}
