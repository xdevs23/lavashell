// SPDX-License-Identifier: GPL-3.0-only
use crate::TestResult;
use crate::guest_side::serve_guest;
use crate::host_side::{
    APP_ID, GraftRouting, IN_ACTIVATED_BOX, SIXTY_HERTZ, ScriptedInput, finish_guest,
    host_app_observing_f11, new_script, play, signal, spawn_guest, stop_guest,
};
use crate::shown::{ActivationTint, GraftShows, HostBackground, Shown, shows, states_once_grafted};
use lavashell_test_fixtures::child_test::running_as_child;
use rustix::process::{Pid, Signal};
use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[test]
fn a_stopped_guest_process_is_not_detached_and_handles_queued_input_after_it_continues()
-> TestResult {
    if running_as_child() {
        return serve_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let stopped = Pid::from_child(guest.process());
    let (host, detaches, f11_seen) = host_app_observing_f11(socket, GraftRouting::Passes)?;
    let wakes = &host.wakes;
    let f11_before_cont = Arc::clone(&f11_seen);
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
        .press_quit(1)
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.quit_intercepted)
        })
        .perform(move || {
            if f11_before_cont.load(Ordering::SeqCst) {
                return Err(io::Error::other(
                    "F11 bubbled before the stopped guest continued",
                ));
            }
            Ok(())
        })
        .perform(signal(stopped, Signal::CONT))
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.host != HostBackground::Untouched)
        })
        .press_space(3)
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft != GraftShows::guest(ActivationTint::Once)
            })
        });
    let frames = play(host.app, script)?;
    finish_guest(guest)?;

    let once = GraftShows::guest(ActivationTint::Once);
    let twice = GraftShows::guest(ActivationTint::Twice);
    assert_eq!(
        states_once_grafted(frames.of_window(APP_ID))?,
        [
            Shown::new(
                HostBackground::Untouched,
                GraftShows::guest(ActivationTint::Never),
                false
            ),
            Shown::new(HostBackground::Untouched, once, false),
            Shown::new(HostBackground::Untouched, once, true),
            Shown::new(HostBackground::AfterFunctionKey, once, true),
            Shown::new(HostBackground::AfterFunctionKey, twice, true),
        ]
    );
    assert_eq!(detaches.causes(), []);
    Ok(())
}
