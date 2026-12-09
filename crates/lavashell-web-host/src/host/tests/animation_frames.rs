// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn a_wanted_frame_requests_one_animation_frame_at_a_time() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    let want = |demand| PlatformRequest::FrameDemand(surface, demand);
    assert_eq!(
        hosting.request(want(FrameDemand::Wanted))?,
        [Seen::Browser(BrowserCommand::RequestAnimationFrame)]
    );
    assert_eq!(hosting.request(want(FrameDemand::Wanted))?, []);
    assert_eq!(
        seen(hosting.host.show_animation_frame(DomTimestamp(100.0))),
        [
            Seen::DisplayReady(surface),
            Seen::Browser(BrowserCommand::RequestAnimationFrame),
        ]
    );
    assert_eq!(hosting.request(want(FrameDemand::Idle))?, []);
    assert_eq!(
        seen(hosting.host.show_animation_frame(DomTimestamp(110.0))),
        []
    );
    assert_eq!(
        hosting.request(want(FrameDemand::Wanted))?,
        [Seen::Browser(BrowserCommand::RequestAnimationFrame)]
    );
    Ok(())
}

#[test]
fn the_refresh_is_reported_from_the_frame_intervals() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let surface = hosting.surface;
    assert_eq!(
        hosting
            .request(PlatformRequest::FrameDemand(surface, FrameDemand::Wanted))?
            .len(),
        1
    );
    let frame = |hosting: &mut Hosting, millis| {
        seen(hosting.host.show_animation_frame(DomTimestamp(millis)))
    };
    for millis in [0.0, 8.0, 16.0] {
        assert_eq!(frame(&mut hosting, millis).len(), 2, "{millis}");
    }
    assert_eq!(
        frame(&mut hosting, 24.0),
        [
            Seen::Output(OutputEvent::Refresh(OUTPUT, Some(Duration::from_millis(8)))),
            Seen::DisplayReady(surface),
            Seen::Browser(BrowserCommand::RequestAnimationFrame),
        ]
    );
    assert_eq!(frame(&mut hosting, 32.0).len(), 2);
    Ok(())
}

#[test]
fn a_frame_demand_for_another_surface_is_ignored() -> TestResult {
    let mut hosting = Hosting::shown()?;
    let other = issued_surface_id(1)?;
    assert_eq!(
        hosting.request(PlatformRequest::FrameDemand(other, FrameDemand::Wanted))?,
        []
    );
    Ok(())
}
