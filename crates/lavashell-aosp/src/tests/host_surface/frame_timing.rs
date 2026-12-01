// SPDX-License-Identifier: GPL-3.0-only
use super::{
    Host, SURFACE, SURFACE_2, Sent, create, display, displayed, served, shown, timeline_host,
    window,
};
use crate::host::host_window::HostWindow;
use crate::host::{AospError, HostMessage};
use crate::platform::{DisplaySurface, SIDE, TestError};
use lavashell_core::frame::{FrameDemand, FrameDueTimes, FrameTimer};
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::Density;
use lavashell_platform::{PlatformRequest, SurfaceRequest};
use std::sync::mpsc;
use std::time::Duration;

const START: Duration = Duration::from_secs(2);

fn encoder_due_times() -> Result<FrameDueTimes, TestError> {
    Ok(FrameDueTimes::new(Duration::from_millis(33), START)?)
}

fn created_app_timed(host: &mut Host) -> Result<mpsc::Receiver<FrameDemand>, TestError> {
    let (demanded, demands) = mpsc::channel();
    let app_timed = HostWindow::app_timed(
        window(&DisplaySurface::new(SIDE, SIDE)),
        encoder_due_times()?,
        move |demand| {
            let _ended_test_reads_nothing = demanded.send(demand);
        },
    );
    host.handle(HostMessage::SurfaceCreated(app_timed))?;
    Ok(demands)
}

fn demand(host: &mut Host, surface: SurfaceId, demand: FrameDemand) -> Result<(), AospError> {
    host.request(PlatformRequest::FrameDemand(surface, demand))
}

#[test]
fn the_due_times_of_an_app_timed_window_are_sent_to_the_runtime_once_it_shows_a_surface()
-> Result<(), TestError> {
    let due_times = encoder_due_times()?;
    let (host, _timeline) = timeline_host(START)?;
    let app_timed = window(&DisplaySurface::new(SIDE, SIDE));
    host.app_timed_surface_created(app_timed, due_times, |_| {});
    let sent = served(host, [PlatformRequest::Surface(create(SURFACE))])?;
    let timed_by_the_app = Sent::TimedBy(SURFACE, FrameTimer::App(due_times));
    assert_eq!(sent.last(), Some(&timed_by_the_app));
    Ok(())
}

#[test]
fn a_frame_demand_for_the_open_surface_is_sent_to_the_app_that_times_its_window()
-> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let demands = created_app_timed(&mut host)?;
    host.execute(create(SURFACE))?;
    demand(&mut host, SURFACE, FrameDemand::Idle)?;
    assert_eq!(demands.try_iter().collect::<Vec<_>>(), [FrameDemand::Idle]);
    Ok(())
}

#[test]
fn a_frame_demand_made_before_the_window_is_created_is_sent_to_the_app_once_it_is()
-> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.execute(create(SURFACE))?;
    demand(&mut host, SURFACE, FrameDemand::Idle)?;
    let demands = created_app_timed(&mut host)?;
    assert_eq!(demands.try_iter().collect::<Vec<_>>(), [FrameDemand::Idle]);
    Ok(())
}

#[test]
fn a_frame_demand_of_a_closed_surface_is_not_sent_to_a_window_created_later()
-> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.execute(create(SURFACE))?;
    demand(&mut host, SURFACE, FrameDemand::Idle)?;
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    host.execute(create(SURFACE_2))?;
    let demands = created_app_timed(&mut host)?;
    assert_eq!(demands.try_iter().collect::<Vec<_>>(), []);
    Ok(())
}

#[test]
fn a_frame_demand_for_a_refused_surface_is_not_sent_to_the_app_that_times_its_window()
-> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let demands = created_app_timed(&mut host)?;
    host.execute(create(SURFACE))?;
    host.execute(create(SURFACE_2))?;
    demand(&mut host, SURFACE_2, FrameDemand::Wanted)?;
    demand(&mut host, SURFACE, FrameDemand::Idle)?;
    assert_eq!(demands.try_iter().collect::<Vec<_>>(), [FrameDemand::Idle]);
    Ok(())
}

#[test]
fn a_frame_demand_for_a_surface_the_host_does_not_have_fails() -> Result<(), TestError> {
    let mut host = shown()?;
    assert!(matches!(
        demand(&mut host, SURFACE_2, FrameDemand::Wanted),
        Err(AospError::UnknownSurface {
            open: Some(SURFACE),
            requested: SURFACE_2
        })
    ));
    Ok(())
}

#[test]
fn the_display_times_a_surface_again_when_a_display_timed_window_replaces_the_app_timed_one()
-> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    let _demands = created_app_timed(&mut host)?;
    host.execute(create(SURFACE))?;
    let _returns_after_the_release = host.destroyed()?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let timed = (host.sent()?.into_iter())
        .filter(|sent| matches!(sent, Sent::TimedBy(..)))
        .collect::<Vec<_>>();
    let due_times = encoder_due_times()?;
    assert_eq!(
        timed,
        [
            Sent::TimedBy(SURFACE, FrameTimer::App(due_times)),
            Sent::TimedBy(SURFACE, FrameTimer::Display),
        ]
    );
    Ok(())
}
