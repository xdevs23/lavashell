// SPDX-License-Identifier: GPL-3.0-only
use crate::TestResult;
use crate::guest_side::{compose_guest, serve_guest};
use crate::host_side::{
    APP_ID, GraftRouting, SIXTY_HERTZ, finish_guest, host_app, last_frame, new_script, play,
    reference_app, spawn_guest,
};
use crate::shown::{ActivationTint, GraftShows, HostBackground, Shown, read_shown, shows};
use lavashell_test_fixtures::child_test::running_as_child;

fn guest_shown(shown: Shown) -> bool {
    shown.graft == GraftShows::guest(ActivationTint::Never)
}

#[test]
fn a_window_shows_the_scene_a_guest_process_streams_as_the_guest_view_draws_it() -> TestResult {
    if running_as_child() {
        return serve_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket, GraftRouting::Passes)?;
    let script = new_script().record_until_shown(APP_ID, &host.wakes, SIXTY_HERTZ, |pixels| {
        shows(pixels, guest_shown)
    });
    let hosted = play(host.app, script)?;
    finish_guest(guest)?;
    let reference = reference_app(compose_guest())?;
    let script = new_script().record_until_shown(APP_ID, &reference.wakes, SIXTY_HERTZ, |pixels| {
        shows(pixels, guest_shown)
    });
    let drawn = play(reference.app, script)?;

    let hosted = last_frame(&hosted)?;
    assert_eq!(
        read_shown(&hosted.decode()?)?,
        Shown::new(
            HostBackground::Untouched,
            GraftShows::guest(ActivationTint::Never),
            false
        )
    );
    assert_eq!(hosted.png, last_frame(&drawn)?.png);
    assert_eq!(detaches.causes(), []);
    Ok(())
}
