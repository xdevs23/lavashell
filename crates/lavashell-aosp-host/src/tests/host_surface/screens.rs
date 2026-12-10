// SPDX-License-Identifier: GPL-3.0-only
use super::{
    Host, MAIN_SCREEN, Sent, added_on, create, create_on, first_surface, laid_out, second_surface,
    served, showing_on, shown, timeline_host, touched_on_seat, two_pixels_per_dp, window,
};
use crate::host::{AospError, AospHostError};
use crate::input::MotionEvent;
use crate::output::HostDisplay;
use crate::tests::TestError;
use crate::tests::motion::{down, finger, holding, mouse, moves, press, up};
use crate::tests::simulated::{DisplaySurface, SIDE};
use crate::tests::simulated::{HostMessage, HostWindow, ScreenMessage};
use lavashell_core::frame::{FrameDemand, FrameDueTimes, FrameTimer};
use lavashell_core::prelude::{DpExt, PixelScale, PxExt, Size};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{PointerButton, TouchId};
use lavashell_platform::{
    CreateRefusal, DeviceEvent, InputSerial, OutputEvent, OutputId, PlatformRequest, SurfaceEvent,
    SurfaceRequest,
};
use lavashell_test_fixtures::issued_surface_id;
use std::collections::BTreeSet;
use std::sync::mpsc;
use std::time::Duration;

mod in_runtime;
mod pointer_icons;

const UNKNOWN: OutputId = OutputId(99);
const CAR_REFRESH: Duration = Duration::from_millis(33);

fn car_display() -> Result<HostDisplay, TestError> {
    Ok(HostDisplay {
        width: SIDE.px(),
        height: (SIDE / 2).px(),
        density: two_pixels_per_dp()?,
        refresh: Some(CAR_REFRESH),
    })
}

fn car_window_created() -> ScreenMessage {
    let car = window(&DisplaySurface::new(SIDE, SIDE / 2));
    ScreenMessage::SurfaceCreated(HostWindow::display_timed(car))
}

fn car_added(car: OutputId) -> Vec<Sent> {
    added_on(
        car,
        Size::new((SIDE / 2).dp(), (SIDE / 4).dp()),
        CAR_REFRESH,
    )
}

fn car_showing(car: OutputId, surface: SurfaceId) -> Result<Vec<Sent>, TestError> {
    let layout = laid_out(surface, PixelScale::SQUARE, SIDE / 2, SIDE / 4);
    Ok(showing_on(car, surface, two_pixels_per_dp()?, layout))
}

fn show_on_added_car(host: &mut Host) -> Result<OutputId, TestError> {
    let car = host.add_screen(car_display()?)?;
    host.on_screen(car, car_window_created())?;
    host.execute(create_on(second_surface()?, car))?;
    Ok(car)
}

fn shown_on_both_screens() -> Result<(Host, OutputId), TestError> {
    let mut host = shown()?;
    let car = show_on_added_car(&mut host)?;
    let _added_and_shown = host.sent()?;
    Ok((host, car))
}

fn touch_down_on(surface: SurfaceId, seat: i64, x: f64, y: f64) -> Sent {
    Sent::Device(DeviceEvent::TouchDown {
        surface,
        sample: touched_on_seat(seat, x, y),
    })
}

fn touch_ids(sent: &[Sent]) -> Vec<TouchId> {
    (sent.iter())
        .flat_map(|sent| match sent {
            Sent::Device(DeviceEvent::TouchDown { sample, .. } | DeviceEvent::TouchUp(sample)) => {
                vec![sample.id]
            }
            Sent::Device(DeviceEvent::TouchMotion(motions)) => (motions.iter())
                .flat_map(|motion| motion.touches.iter().map(|touch| touch.id))
                .collect(),
            _ => Vec::new(),
        })
        .collect()
}

#[test]
fn an_added_screen_shows_a_requested_surface_with_the_display_facts_of_that_screen()
-> Result<(), TestError> {
    let mut host = shown()?;
    let car = show_on_added_car(&mut host)?;
    let mut sent = car_added(car);
    sent.extend(car_showing(car, second_surface()?)?);
    assert_eq!(host.sent()?, sent);
    Ok(())
}

#[test]
fn a_request_for_a_screen_just_added_runs_before_the_host_handles_the_added_screens_message()
-> Result<(), TestError> {
    let mut host = shown()?;
    let car = (host.added.add(car_display()?)).map_err(AospHostError::NumberScreen)?;
    host.execute(create_on(second_surface()?, car))?;
    assert_eq!(host.sent()?, car_added(car));
    host.handle(HostMessage::ScreensAdded)?;
    assert_eq!(host.sent()?, []);
    Ok(())
}

#[test]
fn a_surface_requested_on_a_screen_the_host_does_not_have_is_refused_as_an_unknown_output()
-> Result<(), TestError> {
    let mut host = shown()?;
    host.execute(create_on(second_surface()?, UNKNOWN))?;
    let refusal = CreateRefusal::UnknownOutput(UNKNOWN);
    assert_eq!(
        host.sent()?,
        [Sent::CreateRefused(second_surface()?, refusal)]
    );
    host.execute(SurfaceRequest::Destroy(second_surface()?))?;
    host.frame()?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(first_surface()?)]);
    Ok(())
}

#[test]
fn a_surface_refused_on_one_screen_leaves_the_surface_of_every_other_screen_shown()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    let again = issued_surface_id(3)?;
    host.execute(create_on(again, car))?;
    let refusal = CreateRefusal::OutputOccupied {
        output: car,
        shown: second_surface()?,
    };
    assert_eq!(host.sent()?, [Sent::CreateRefused(again, refusal)]);
    host.request(PlatformRequest::FrameDemand(again, FrameDemand::Wanted))?;
    host.execute(SurfaceRequest::Destroy(again))?;
    host.on_screen(car, ScreenMessage::DisplayReady)?;
    host.frame()?;
    let ready = [
        Sent::DisplayReady(second_surface()?),
        Sent::DisplayReady(first_surface()?),
    ];
    assert_eq!(host.sent()?, ready);
    Ok(())
}

#[test]
fn closing_a_surface_allows_a_new_surface_only_on_the_screen_that_showed_it()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    host.execute(SurfaceRequest::Destroy(second_surface()?))?;
    host.execute(SurfaceRequest::Release(second_surface()?))?;
    let again = issued_surface_id(3)?;
    host.execute(create_on(again, car))?;
    let mut sent = vec![Sent::Detach(second_surface()?)];
    sent.extend(car_showing(car, again)?);
    assert_eq!(host.sent()?, sent);
    let beside_main = issued_surface_id(4)?;
    host.execute(create(beside_main))?;
    let refusal = CreateRefusal::OutputOccupied {
        output: MAIN_SCREEN,
        shown: first_surface()?,
    };
    assert_eq!(host.sent()?, [Sent::CreateRefused(beside_main, refusal)]);
    Ok(())
}

#[test]
fn a_touch_goes_to_the_surface_on_the_screen_that_received_it() -> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    let touch = || MotionEvent::touch(0, down(0, finger(0, 8.0, 4.0)));
    host.motion_on(car, touch())?;
    host.motion(touch())?;
    let touched = [
        touch_down_on(second_surface()?, 0, 4.0, 2.0),
        touch_down_on(first_surface()?, 1, 8.0, 4.0),
    ];
    assert_eq!(host.sent()?, touched);
    Ok(())
}

#[test]
fn touches_with_equal_ids_on_two_screens_are_reported_with_different_ids_from_down_to_up()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    let at = |x| finger(0, x, 4.0);
    for action in [down(0, at(8.0)), moves(4, at(10.0)), up(8, at(10.0))] {
        host.motion_on(car, MotionEvent::touch(0, action.clone()))?;
        host.motion_on(MAIN_SCREEN, MotionEvent::touch(0, action))?;
    }
    let [car, main] = [0, 1].map(|seat| TouchId { seat, point: 0 });
    assert_eq!(touch_ids(&host.sent()?), [car, main, car, main, car, main]);
    Ok(())
}

#[test]
fn button_presses_on_two_screens_are_reported_with_different_serials() -> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    let pressed = || mouse(press(20, holding(4.0, 2.0), PointerButton::Primary));
    host.motion_on(car, pressed())?;
    host.motion(pressed())?;
    let serials: Vec<InputSerial> = (host.sent()?.into_iter())
        .filter_map(|sent| match sent {
            Sent::Device(DeviceEvent::Button { serial, .. }) => Some(serial),
            _ => None,
        })
        .collect();
    assert!(matches!(serials.as_slice(), [car, main] if car != main));
    Ok(())
}

#[test]
fn a_display_frame_makes_ready_only_the_surface_that_requested_it() -> Result<(), TestError> {
    let (mut host, _car) = shown_on_both_screens()?;
    host.handle(HostMessage::DisplayFrame {
        requested: BTreeSet::from([first_surface()?]),
        timing: None,
    })?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(first_surface()?)]);
    Ok(())
}

#[test]
fn a_frame_on_the_timeline_makes_only_the_surface_of_the_main_screen_ready() -> Result<(), TestError>
{
    let (mut host, _car) = shown_on_both_screens()?;
    host.frame()?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(first_surface()?)]);
    Ok(())
}

#[test]
fn a_screen_makes_its_own_surface_ready_without_the_display_of_the_main_screen()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    host.on_screen(car, ScreenMessage::DisplayReady)?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(second_surface()?)]);
    Ok(())
}

#[test]
fn each_added_screen_is_an_output_and_its_surface_follows_the_timer_of_its_own_window()
-> Result<(), TestError> {
    let start = Duration::from_secs(2);
    let due_times = FrameDueTimes::new(CAR_REFRESH, start)?;
    let (host, main, _timeline) = timeline_host(start)?;
    let car = host.add_screen(car_display()?)?;
    let other = host.add_screen(car_display()?)?;
    main.surface_created(window(&DisplaySurface::new(SIDE, SIDE)));
    let car_window = window(&DisplaySurface::new(SIDE, SIDE / 2));
    car.app_timed_surface_created(car_window, due_times, |_| {});
    let requested = [
        create(first_surface()?),
        create_on(second_surface()?, car.output()),
    ];
    let sent = served(host, requested.map(PlatformRequest::Surface))?.sent;
    let added = (sent.iter())
        .filter(|sent| matches!(sent, Sent::Output(OutputEvent::Added(_))))
        .collect::<Vec<_>>();
    let outputs = [main.output(), car.output(), other.output()]
        .map(|output| Sent::Output(OutputEvent::Added(output)));
    assert_eq!(added, outputs.each_ref());
    let timed = (sent.iter())
        .filter(|sent| matches!(sent, Sent::TimedBy(_, FrameTimer::App(_))))
        .collect::<Vec<_>>();
    let timed_by_the_app = Sent::TimedBy(second_surface()?, FrameTimer::App(due_times));
    assert_eq!(timed, [&timed_by_the_app]);
    Ok(())
}

#[test]
fn a_removed_screen_reports_that_its_surface_left_and_closed_and_that_the_output_is_gone()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    host.handle(HostMessage::ScreenRemoved(car))?;
    let removal = [
        Sent::Output(OutputEvent::Left(car, second_surface()?)),
        Sent::Surface(second_surface()?, SurfaceEvent::Closed),
        Sent::Output(OutputEvent::Removed(car)),
    ];
    assert_eq!(host.sent()?, removal);
    Ok(())
}

#[test]
fn the_surface_of_a_removed_screen_closes_like_any_other_and_then_the_screen_is_gone()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    host.handle(HostMessage::ScreenRemoved(car))?;
    let _removal_reported = host.sent()?;
    let again = issued_surface_id(3)?;
    host.execute(create_on(again, car))?;
    let refusal = CreateRefusal::UnknownOutput(car);
    assert_eq!(host.sent()?, [Sent::CreateRefused(again, refusal)]);
    host.execute(SurfaceRequest::Destroy(second_surface()?))?;
    host.execute(SurfaceRequest::Release(second_surface()?))?;
    assert_eq!(host.sent()?, [Sent::Detach(second_surface()?)]);
    assert!(matches!(
        host.handle(HostMessage::ScreenRemoved(car)),
        Err(AospError::NoScreen(missing)) if missing == car
    ));
    host.execute(SurfaceRequest::Destroy(first_surface()?))?;
    assert_eq!(host.sent()?, [Sent::Detach(first_surface()?)]);
    Ok(())
}

#[test]
fn a_destroy_waiting_while_its_screen_is_removed_returns_after_the_release() -> Result<(), TestError>
{
    let (mut host, car) = shown_on_both_screens()?;
    let (retired, waiter) = mpsc::sync_channel(1);
    host.on_screen(car, ScreenMessage::SurfaceDestroyed(retired))?;
    host.handle(HostMessage::ScreenRemoved(car))?;
    host.execute(SurfaceRequest::Destroy(second_surface()?))?;
    host.execute(SurfaceRequest::Release(second_surface()?))?;
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn a_surface_released_while_its_window_is_lost_closes_after_its_screen_is_removed()
-> Result<(), TestError> {
    let (mut host, car) = shown_on_both_screens()?;
    let (retired, waiter) = mpsc::sync_channel(1);
    host.on_screen(car, ScreenMessage::SurfaceDestroyed(retired))?;
    host.execute(SurfaceRequest::DetachWindow(second_surface()?))?;
    host.execute(SurfaceRequest::Release(second_surface()?))?;
    host.handle(HostMessage::ScreenRemoved(car))?;
    let lost_and_removed = [
        Sent::Surface(second_surface()?, SurfaceEvent::WindowLost),
        Sent::Detach(second_surface()?),
        Sent::Surface(second_surface()?, SurfaceEvent::Closed),
        Sent::Output(OutputEvent::Removed(car)),
    ];
    assert_eq!(host.sent()?, lost_and_removed);
    host.execute(SurfaceRequest::Destroy(second_surface()?))?;
    host.execute(SurfaceRequest::Release(second_surface()?))?;
    let second = host.execute(SurfaceRequest::Release(second_surface()?));
    assert!(matches!(
        second,
        Err(AospError::UnknownSurface(unknown)) if unknown == second_surface()?
    ));
    assert_eq!(host.sent()?, [Sent::Detach(second_surface()?)]);
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn dropping_the_handle_of_an_added_screen_removes_the_screen() -> Result<(), TestError> {
    let (host, main, _timeline) = timeline_host(Duration::from_secs(2))?;
    let car = host.add_screen(car_display()?)?;
    let (main_output, car_output) = (main.output(), car.output());
    drop(car);
    let sent = served(host, [])?.sent;
    let outputs = (sent.into_iter())
        .filter(|sent| {
            matches!(
                sent,
                Sent::Output(OutputEvent::Added(_) | OutputEvent::Removed(_))
            )
        })
        .collect::<Vec<_>>();
    let expected = [
        OutputEvent::Added(main_output),
        OutputEvent::Added(car_output),
        OutputEvent::Removed(car_output),
    ];
    assert_eq!(outputs, expected.map(Sent::Output));
    Ok(())
}

#[test]
fn the_main_screen_of_the_link_is_the_screen_the_host_was_created_with() -> Result<(), TestError> {
    let (host, main, _timeline) = timeline_host(Duration::from_secs(2))?;
    let _car = host.add_screen(car_display()?)?;
    let linked = host.serve(|link| link.main_screen())?;
    assert_eq!(linked, main.output());
    Ok(())
}
