// SPDX-License-Identifier: GPL-3.0-only
use crate::captured_log::{capture_warnings, warned_on_this_thread};
use crate::guest_side::{
    destroy_unknown_surface, send_garbage_after_hello, send_garbage_instead_of_hello, serve_guest,
    settle_input_twice, settle_unsent_input,
};
use crate::host_side::{
    APP_ID, DetachCause, Detaches, GraftRouting, Host, IN_ACTIVATED_BOX, IN_STRIP, SIXTY_HERTZ,
    ScriptedInput, finish_guest, host_app, new_script, play, spawn_guest, stop_guest,
};
use crate::shown::{ActivationTint, GraftShows, HostBackground, Shown, shows, states_once_grafted};
use crate::{TestError, TestResult};
use lavashell_test_fixtures::child_test::running_as_child;
use lavashell_test_platform::HostScript;
use rustix::process::Pid;

fn broken_box_then_wheel(host: Host, script: HostScript) -> Result<Vec<Shown>, TestError> {
    let script = script
        .record_until_shown(APP_ID, &host.wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.graft == GraftShows::BrokenBox)
        })
        .scroll_wheel(IN_STRIP)?
        .record_until_rest(SIXTY_HERTZ);
    let frames = play(host.app, script)?;
    states_once_grafted(frames.of_window(APP_ID))
}

fn warned_detach_cause(detaches: &Detaches) -> Option<DetachCause> {
    match (detaches.causes().as_slice(), detaches.messages().as_slice()) {
        ([cause], [message])
            if warned_on_this_thread(&format!("detached the guest: {message}")) =>
        {
            Some(*cause)
        }
        _ => None,
    }
}

fn assert_broken_box_after_invalid_stream(expected: DetachCause) -> TestResult {
    capture_warnings();
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let states = broken_box_then_wheel(host, new_script())?;
    finish_guest(guest)?;

    assert_eq!(
        states,
        [
            Shown::new(HostBackground::Untouched, GraftShows::BrokenBox, false),
            Shown::new(HostBackground::AfterWheel, GraftShows::BrokenBox, false),
        ]
    );
    assert_eq!(warned_detach_cause(&detaches), Some(expected));
    Ok(())
}

#[test]
fn the_host_shows_a_broken_box_and_still_handles_input_after_the_guest_process_is_killed()
-> TestResult {
    if running_as_child() {
        return serve_guest();
    }
    capture_warnings();
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let script = new_script()
        .record_until_shown(APP_ID, &host.wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft == GraftShows::guest(ActivationTint::Never)
            })
        })
        .perform(move || guest.kill().map(|ended| assert!(!ended.success())));
    let states = broken_box_then_wheel(host, script)?;

    assert_eq!(
        states,
        [
            Shown::new(
                HostBackground::Untouched,
                GraftShows::guest(ActivationTint::Never),
                false
            ),
            Shown::new(HostBackground::Untouched, GraftShows::BrokenBox, false),
            Shown::new(HostBackground::AfterWheel, GraftShows::BrokenBox, false),
        ]
    );
    assert_eq!(
        warned_detach_cause(&detaches),
        Some(DetachCause::PeerExited)
    );
    Ok(())
}

#[test]
fn the_host_shows_a_broken_box_and_still_handles_input_after_the_guest_process_sends_garbage()
-> TestResult {
    if running_as_child() {
        return send_garbage_after_hello();
    }
    assert_broken_box_after_invalid_stream(DetachCause::UnknownFrameKind)
}

#[test]
fn the_host_shows_a_broken_box_when_the_guest_process_sends_garbage_instead_of_a_hello()
-> TestResult {
    if running_as_child() {
        return send_garbage_instead_of_hello();
    }
    assert_broken_box_after_invalid_stream(DetachCause::BadHandshake)
}

#[test]
fn the_host_shows_a_broken_box_when_the_guest_process_settles_input_the_host_never_sent()
-> TestResult {
    if running_as_child() {
        return settle_unsent_input();
    }
    assert_broken_box_after_invalid_stream(DetachCause::UnsentInput)
}

#[test]
fn the_host_shows_a_broken_box_when_the_guest_process_settles_one_input_twice() -> TestResult {
    if running_as_child() {
        return settle_input_twice();
    }
    capture_warnings();
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let script = new_script().click(IN_ACTIVATED_BOX, 1)?;
    let states = broken_box_then_wheel(host, script)?;
    finish_guest(guest)?;

    assert_eq!(
        states,
        [
            Shown::new(HostBackground::Untouched, GraftShows::BrokenBox, false),
            Shown::new(HostBackground::AfterWheel, GraftShows::BrokenBox, false),
        ]
    );
    assert_eq!(
        warned_detach_cause(&detaches),
        Some(DetachCause::UnsentInput)
    );
    Ok(())
}

#[test]
fn the_host_shows_a_broken_box_when_the_guest_process_destroys_a_surface_it_never_got() -> TestResult
{
    if running_as_child() {
        return destroy_unknown_surface();
    }
    assert_broken_box_after_invalid_stream(DetachCause::UnknownSurface)
}

#[test]
fn input_the_guest_process_never_answered_reaches_the_host_once_the_guest_is_killed() -> TestResult
{
    if running_as_child() {
        return serve_guest();
    }
    capture_warnings();
    let (guest, socket) = spawn_guest()?;
    let stopped = Pid::from_child(guest.process());
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let wakes = &host.wakes;
    let script = new_script()
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft == GraftShows::guest(ActivationTint::Never)
            })
        })
        .click(IN_ACTIVATED_BOX, 1)?
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft == GraftShows::guest(ActivationTint::Once)
            })
        })
        .perform(stop_guest(stopped))
        .press_f11(2)
        .record_until_rest(SIXTY_HERTZ)
        .perform(move || guest.kill().map(|ended| assert!(!ended.success())))
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.host == HostBackground::AfterFunctionKey
            })
        });
    let frames = play(host.app, script)?;

    let states = states_once_grafted(frames.of_window(APP_ID))?;
    assert_eq!(
        states.last(),
        Some(&Shown::new(
            HostBackground::AfterFunctionKey,
            GraftShows::BrokenBox,
            false
        ))
    );
    assert!(
        (states.iter())
            .filter(|shown| shown.graft != GraftShows::BrokenBox)
            .all(|shown| shown.host == HostBackground::Untouched)
    );
    assert_eq!(
        warned_detach_cause(&detaches),
        Some(DetachCause::PeerExited)
    );
    Ok(())
}
