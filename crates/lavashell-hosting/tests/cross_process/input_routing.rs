// SPDX-License-Identifier: GPL-3.0-only
use crate::TestResult;
use crate::guest_side::serve_guest;
use crate::host_side::{
    APP_ID, GraftRouting, IN_ACTIVATED_BOX, IN_STRIP, SIXTY_HERTZ, ScriptedInput, finish_guest,
    host_app, new_script, play, spawn_guest,
};
use crate::shown::{ActivationTint, GraftShows, HostBackground, Shown, shows, states_once_grafted};
use lavashell_test_fixtures::child_test::running_as_child;

const TWICE_WITHOUT_QUIT: GraftShows = GraftShows::Guest {
    activations: ActivationTint::Twice,
    quit_seen: false,
};

#[test]
fn the_guest_process_handles_input_it_accepts_and_sends_the_rest_to_the_host() -> TestResult {
    if running_as_child() {
        return serve_guest();
    }
    let (guest, socket) = spawn_guest()?;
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
        .press_quit(1)
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.quit_intercepted)
        })
        .press_space(2)
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                !matches!(
                    shown.graft,
                    GraftShows::Guest {
                        activations: ActivationTint::Once,
                        ..
                    }
                )
            })
        })
        .press_f11(3)
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.host != HostBackground::Untouched)
        })
        .scroll_wheel(IN_ACTIVATED_BOX)?
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.host != HostBackground::AfterFunctionKey
            })
        });
    let frames = play(host.app, script)?;
    finish_guest(guest)?;

    let never = GraftShows::guest(ActivationTint::Never);
    let once = GraftShows::guest(ActivationTint::Once);
    assert_eq!(
        states_once_grafted(frames.of_window(APP_ID))?,
        [
            Shown::new(HostBackground::Untouched, never, false),
            Shown::new(HostBackground::Untouched, once, false),
            Shown::new(HostBackground::Untouched, once, true),
            Shown::new(HostBackground::Untouched, TWICE_WITHOUT_QUIT, true),
            Shown::new(HostBackground::AfterFunctionKey, TWICE_WITHOUT_QUIT, true),
            Shown::new(HostBackground::AfterWheel, TWICE_WITHOUT_QUIT, true),
        ]
    );
    assert_eq!(detaches.causes(), []);
    Ok(())
}

#[test]
fn a_host_node_that_stops_input_does_not_forward_it_to_the_guest_process() -> TestResult {
    if running_as_child() {
        return serve_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::StopsUntilStripActivated)?;
    let wakes = &host.wakes;
    let script = new_script()
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft == GraftShows::guest(ActivationTint::Never)
            })
        })
        .click(IN_ACTIVATED_BOX, 1)?
        .press_space(1)
        .scroll_wheel(IN_ACTIVATED_BOX)?
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| shown.host == HostBackground::AfterWheel)
        })
        .click(IN_STRIP, 2)?
        .record_until_rest(SIXTY_HERTZ)
        .click(IN_ACTIVATED_BOX, 3)?
        .record_until_shown(APP_ID, wakes, SIXTY_HERTZ, |pixels| {
            shows(pixels, |shown| {
                shown.graft != GraftShows::guest(ActivationTint::Never)
            })
        });
    let frames = play(host.app, script)?;
    finish_guest(guest)?;

    let states = states_once_grafted(frames.of_window(APP_ID))?;
    assert!(states.contains(&Shown::new(
        HostBackground::AfterWheel,
        GraftShows::guest(ActivationTint::Never),
        false
    )));
    let mut grafts: Vec<GraftShows> = states.iter().map(|shown| shown.graft).collect();
    grafts.dedup();
    assert_eq!(
        grafts,
        [
            GraftShows::guest(ActivationTint::Never),
            GraftShows::guest(ActivationTint::Once)
        ]
    );
    assert_eq!(detaches.causes(), []);
    Ok(())
}
