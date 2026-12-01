// SPDX-License-Identifier: GPL-3.0-only
use super::motion::{down, finger, hovering, mouse};
use crate::host::added_screens::AddedScreens;
use crate::host::host_window::HostWindow;
use crate::host::{
    AospError, AospHost, AospReports, FrameTimeline, HostMessage, HostScreen, HostState,
    ScreenMessage,
};
use crate::input::{MotionEvent, MouseAction};
use crate::layout_size::LayoutSize;
use crate::native_window::{NativeWindow, Presentation};
use crate::output::HostDisplay;
use crate::platform::{DisplaySurface, SIDE, TestError};
use crate::settings::HostConfiguration;
use crate::streams::AospStreams;
use icu_locale_core::langid;
use lavashell_actor::{Merge, MergeEffect, Receiver, Sender, SteppedClock, SystemClock, mailbox};
use lavashell_core::animation::PlaybackRate;
use lavashell_core::frame::{FrameDemand, FrameTimer};
use lavashell_core::output::{MonitorInfo, OutputRequest};
use lavashell_core::platform::fixture::system_palettes;
use lavashell_core::platform::{AnimationSpeed, ColorScheme, GestureThresholds, LayoutDirection};
use lavashell_core::preferences::{Appearance, MotionPreference, TextScaling};
use lavashell_core::prelude::{Density, Dp, DpExt, FrameTime, PixelScale, Point, PxExt, Size};
use lavashell_core::surface::SurfaceId;
use lavashell_core::ui::{PointerKind, TouchId};
use lavashell_core::view::fixture::input_time_at_millis;
use lavashell_core::view::{Cursor, TouchSample};
use lavashell_core::window::{Edges, WindowCapabilities, WindowState};
use lavashell_platform::{
    CreateRefusal, DeviceEvent, InputRequest, OutputEvent, OutputId, PlatformEvent, PlatformLinks,
    PlatformRequest, PointerDevice, Reports, Role, SettingsEvent, StreamTask, SurfaceAppearance,
    SurfaceAttachment, SurfaceControl, SurfaceEvent, SurfaceRequest, SurfaceSpec, TimingEvent,
    WatchEvent, WatchRequest, WindowPlacement, WindowRole,
};
use std::sync::{Arc, mpsc};
use std::time::Duration;

mod frame_timing;
mod host_display;
mod layout_size;
mod screens;
mod watches;

const MAIN_SCREEN: OutputId = OutputId(0);
const MOUSE: PointerDevice = PointerDevice(MAIN_SCREEN.0);
const SURFACE_2: SurfaceId = SurfaceId::numbered(2);

const SURFACE: SurfaceId = SurfaceId::numbered(1);

const REFRESH: Duration = Duration::from_millis(16);
const ANIMATION_SPEED: AnimationSpeed = AnimationSpeed::Off;
const GESTURES: GestureThresholds = GestureThresholds {
    slop: Dp::new(8.0),
    long_press: Duration::from_millis(400),
    double_press: Duration::from_millis(300),
};

#[derive(Debug, PartialEq)]
enum Sent {
    Surface(SurfaceId, SurfaceEvent),
    CreateRefused(SurfaceId, CreateRefusal),
    Output(OutputEvent),
    Settings(SettingsEvent),
    Device(DeviceEvent),
    Watch(WatchEvent),
    WatchesEnded,
    DisplayReady(SurfaceId),
    TimedBy(SurfaceId, FrameTimer),
    Attach(SurfaceId),
    Presenting(Option<Duration>),
    Detach(SurfaceId),
    Unexpected,
}

impl Merge for Sent {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

fn reports() -> (AospReports, Receiver<Sent>) {
    let (sender, sent) = mailbox();
    (reports_sent_to(&sender), sent)
}

fn reports_sent_to(sender: &Sender<Sent>) -> AospReports {
    Reports {
        view: sender.outlet(|event: PlatformEvent| match event {
            PlatformEvent::Surface(surface, event) => Sent::Surface(surface, event),
            PlatformEvent::CreateRefused(surface, refusal) => Sent::CreateRefused(surface, refusal),
            PlatformEvent::Output(event) => Sent::Output(event),
            PlatformEvent::Settings(event) => Sent::Settings(event),
            PlatformEvent::Device(event) => Sent::Device(event),
            PlatformEvent::Watch(event) => Sent::Watch(event),
            _ => Sent::Unexpected,
        }),
        scheduler: sender.outlet(|event: TimingEvent| match event {
            TimingEvent::DisplayReady(surface) => Sent::DisplayReady(surface),
            TimingEvent::TimedBy { surface, timer } => Sent::TimedBy(surface, timer),
            _ => Sent::Unexpected,
        }),
        renderer: sender.outlet(
            |attachment: SurfaceAttachment<NativeWindow, _>| match attachment {
                SurfaceAttachment::Attach(attach) => Sent::Attach(attach.surface),
                SurfaceAttachment::Control { message, .. } => match message {},
                SurfaceAttachment::Detach(surface) => Sent::Detach(surface),
            },
        ),
        streams: sender.outlet(|_: StreamTask<AospStreams>| Sent::Unexpected),
        clock: Arc::new(SystemClock::start()),
    }
}

struct Host {
    state: HostState,
    added: AddedScreens,
    requests: Sender<PlatformRequest>,
    received: Receiver<PlatformRequest>,
    reports: AospReports,
    sent: Receiver<Sent>,
}

impl Host {
    fn new(display: HostDisplay) -> Self {
        let (sender, sent) = mailbox();
        let reports = reports_sent_to(&sender);
        let (requests, received) = mailbox();
        let added = AddedScreens::new(display);
        let mut state = HostState::new(Presentation::AtFrameTime, added.clone(), move || {
            let _ended_test_reads_nothing = sender.push(Sent::WatchesEnded);
        });
        state.screens.admit_added(&reports);
        Self {
            state,
            added,
            requests,
            received,
            reports,
            sent,
        }
    }

    fn sent(&self) -> Result<Vec<Sent>, TestError> {
        Ok(self.sent.take_arrived()?)
    }

    fn next_sent(&self) -> Result<Vec<Sent>, TestError> {
        Ok(self.sent.take()?)
    }

    fn handle(&mut self, message: HostMessage) -> Result<(), AospError> {
        let _requests_open_while_the_host_lives =
            self.state.handle(message, &self.received, &self.reports)?;
        Ok(())
    }

    fn request(&mut self, request: PlatformRequest) -> Result<(), AospError> {
        let _received_by_this_host = self.requests.push(request);
        self.handle(HostMessage::Requests)
    }

    fn execute(&mut self, request: SurfaceRequest) -> Result<(), AospError> {
        self.request(PlatformRequest::Surface(request))
    }

    fn watch(&mut self, request: WatchRequest) -> Result<(), AospError> {
        self.request(PlatformRequest::Watch(request))
    }

    fn add_screen(&mut self, display: HostDisplay) -> Result<OutputId, AospError> {
        let output = (self.added.add(display)).map_err(AospError::NumberScreen)?;
        self.handle(HostMessage::ScreensAdded)?;
        Ok(output)
    }

    fn on_screen(&mut self, output: OutputId, message: ScreenMessage) -> Result<(), AospError> {
        self.handle(HostMessage::Screen(output, message))
    }

    fn on_main_screen(&mut self, message: ScreenMessage) -> Result<(), AospError> {
        self.on_screen(MAIN_SCREEN, message)
    }

    fn created(&mut self, window: NativeWindow) -> Result<(), AospError> {
        let window = HostWindow::display_timed(window);
        self.on_main_screen(ScreenMessage::SurfaceCreated(window))
    }

    fn changed(&mut self) -> Result<(), AospError> {
        self.on_main_screen(ScreenMessage::SurfaceChanged)
    }

    fn set_layout_size(&mut self, size: Option<LayoutSize>) -> Result<(), AospError> {
        self.on_main_screen(ScreenMessage::LayoutSize(size))
    }

    fn display_changed(&mut self, display: HostDisplay) -> Result<(), AospError> {
        self.on_main_screen(ScreenMessage::DisplayChanged(display))
    }

    fn destroyed(&mut self) -> Result<mpsc::Receiver<()>, AospError> {
        let (retired, waiter) = mpsc::sync_channel(1);
        self.on_main_screen(ScreenMessage::SurfaceDestroyed(retired))?;
        Ok(waiter)
    }

    fn frame(&mut self) -> Result<(), AospError> {
        self.handle(HostMessage::TimelineFrame {
            clock: SteppedClock::default(),
            at: REFRESH,
        })
    }

    fn motion(&mut self, event: MotionEvent) -> Result<(), AospError> {
        self.motion_on(MAIN_SCREEN, event)
    }

    fn motion_on(&mut self, output: OutputId, event: MotionEvent) -> Result<(), AospError> {
        self.handle(HostMessage::Motion(output, event))
    }

    fn destroy_returned(self, waiter: &mpsc::Receiver<()>) -> bool {
        drop(self);
        waiter.recv().is_ok()
    }
}

fn create(surface: SurfaceId) -> SurfaceRequest {
    create_as(surface, window_role(WindowPlacement::Windowed))
}

fn create_on(surface: SurfaceId, output: OutputId) -> SurfaceRequest {
    let placement = WindowPlacement::Fullscreen {
        output: Some(output),
    };
    create_as(surface, window_role(placement))
}

fn window_role(placement: WindowPlacement) -> Role {
    Role::Window(WindowRole {
        title: "app".to_owned(),
        app_id: "test.app".to_owned(),
        min_size: None,
        placement,
        draws_decorations: false,
    })
}

fn create_as(surface: SurfaceId, role: Role) -> SurfaceRequest {
    let appearance = SurfaceAppearance {
        transparent: false,
        output: OutputRequest::default(),
        hdr_metadata: None,
        background_blur: false,
    };
    let spec = SurfaceSpec {
        size: Size::new(320.dp(), 240.dp()),
        appearance,
        role,
    };
    SurfaceRequest::Create {
        surface,
        spec: Box::new(spec),
    }
}

fn window(display: &DisplaySurface) -> NativeWindow {
    NativeWindow::new(display.window())
}

fn display(density: Density) -> HostDisplay {
    HostDisplay {
        width: SIDE.px(),
        height: SIDE.px(),
        density,
        refresh: Some(REFRESH),
    }
}

fn two_pixels_per_dp() -> Result<Density, TestError> {
    Ok(Density::from_ratio(2.0, 1.0)?)
}

fn added(side: i32) -> Vec<Sent> {
    added_on(MAIN_SCREEN, square(side), REFRESH)
}

fn added_on(output: OutputId, size: Size, refresh: Duration) -> Vec<Sent> {
    let mut reported = vec![Sent::Output(OutputEvent::Added(output))];
    reported.extend(updated_on(output, size, refresh));
    reported
}

fn updated(side: i32) -> [Sent; 2] {
    updated_on(MAIN_SCREEN, square(side), REFRESH)
}

fn updated_on(output: OutputId, size: Size, refresh: Duration) -> [Sent; 2] {
    let monitor = MonitorInfo {
        name: None,
        size,
        physical_size: None,
    };
    [
        Sent::Output(OutputEvent::Updated(output, monitor)),
        Sent::Output(OutputEvent::Refresh(output, Some(refresh))),
    ]
}

fn square(side: i32) -> Size {
    Size::new(side.dp(), side.dp())
}

fn displayed(display: HostDisplay) -> Result<Host, TestError> {
    let host = Host::new(display);
    let _output_reported = host.sent()?;
    Ok(host)
}

fn timeline_host(start: Duration) -> Result<(AospHost, HostScreen, FrameTimeline), AospError> {
    AospHost::with_frame_timeline(
        display(Density::ONE),
        configuration(ColorScheme::Light),
        ANIMATION_SPEED,
        start,
    )
}

fn configuration(color_scheme: ColorScheme) -> HostConfiguration {
    HostConfiguration {
        color_scheme,
        locales: vec![langid!("en")],
        text_scaling: Some(TextScaling::default()),
        layout_direction: Some(LayoutDirection::RightToLeft),
        gestures: Some(GESTURES),
        system_palettes: system_palettes(),
    }
}

fn appearance(color_scheme: ColorScheme, motion: MotionPreference) -> SettingsEvent {
    SettingsEvent::Appearance(Appearance {
        motion: Some(motion),
        color_scheme: Some(color_scheme),
        ..Appearance::default()
    })
}

fn settings(color_scheme: ColorScheme) -> [Sent; 6] {
    [
        appearance(color_scheme, MotionPreference::Reduced),
        SettingsEvent::Locales(vec![langid!("en")]),
        SettingsEvent::TextScaling(TextScaling::default()),
        SettingsEvent::LayoutDirection(LayoutDirection::RightToLeft),
        SettingsEvent::Gestures(GESTURES),
        SettingsEvent::SystemPalettes(system_palettes()),
    ]
    .map(Sent::Settings)
}

fn started(configured: impl IntoIterator<Item = Sent>) -> Vec<Sent> {
    let mut reported = added(SIDE);
    reported.extend(configured);
    reported.push(Sent::Settings(SettingsEvent::AnimationSpeed(
        ANIMATION_SPEED,
    )));
    reported
}

fn host_with(configuration: HostConfiguration) -> Result<(AospHost, HostScreen), AospError> {
    let (host, screen, _timeline) = AospHost::with_frame_timeline(
        display(Density::ONE),
        configuration,
        ANIMATION_SPEED,
        REFRESH,
    )?;
    Ok((host, screen))
}

fn served(
    host: AospHost,
    requested: impl IntoIterator<Item = PlatformRequest>,
) -> Result<Vec<Sent>, TestError> {
    let (requests, received) = mailbox();
    for request in requested {
        requests.push(request)?;
    }
    drop(requests);
    let (reports, sent) = reports();
    host.serve(|link| {
        link.serve(PlatformLinks {
            reports,
            requests: received,
        })
    })??;
    Ok(sent.take_arrived()?)
}

fn configured(surface: SurfaceId, width: i32, height: i32) -> Sent {
    let display_filling = WindowState {
        maximized: false,
        fullscreen: false,
        tiled: Edges::all(),
        suspended: false,
        capabilities: WindowCapabilities::default(),
    };
    let configured = SurfaceEvent::Configured {
        width: Some(width.dp()),
        height: Some(height.dp()),
        token: None,
        window: Some(display_filling),
    };
    Sent::Surface(surface, configured)
}

fn laid_out(surface: SurfaceId, scale: PixelScale, width: i32, height: i32) -> [Sent; 2] {
    let scaled = Sent::Surface(surface, SurfaceEvent::ScaleChanged(scale));
    [scaled, configured(surface, width, height)]
}

fn showing(
    surface: SurfaceId,
    density: Density,
    layout: impl IntoIterator<Item = Sent>,
) -> Vec<Sent> {
    showing_on(MAIN_SCREEN, surface, density, layout)
}

fn showing_on(
    output: OutputId,
    surface: SurfaceId,
    density: Density,
    layout: impl IntoIterator<Item = Sent>,
) -> Vec<Sent> {
    let attached = [
        Sent::Attach(surface),
        Sent::Surface(surface, SurfaceEvent::DensityChanged(density)),
    ];
    let entered_and_timed = [
        Sent::Output(OutputEvent::Entered(output, surface)),
        Sent::TimedBy(surface, FrameTimer::Display),
    ];
    (attached.into_iter().chain(layout).chain(entered_and_timed)).collect()
}

fn touched(x: f64, y: f64) -> TouchSample {
    touched_on_seat(0, x, y)
}

fn touched_on_seat(seat: i64, x: f64, y: f64) -> TouchSample {
    TouchSample {
        id: TouchId { seat, point: 0 },
        at: Point::new(x.dp(), y.dp()),
        kind: PointerKind::Finger,
        time: input_time_at_millis(0),
    }
}

fn touch_down(sample: TouchSample) -> Sent {
    Sent::Device(DeviceEvent::TouchDown {
        surface: SURFACE,
        sample,
    })
}

fn shown() -> Result<Host, TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    host.execute(create(SURFACE))?;
    let _attached_and_configured = host.sent()?;
    Ok(host)
}

#[test]
fn a_surface_requested_before_the_host_surface_is_shown_with_it() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.execute(create(SURFACE))?;
    host.frame()?;
    assert_eq!(host.sent()?, []);
    host.created(window(&DisplaySurface::new(SIDE, SIDE / 2)))?;
    host.frame()?;
    let square = laid_out(SURFACE, PixelScale::SQUARE, SIDE, SIDE / 2);
    let mut shown = showing(SURFACE, Density::ONE, square);
    shown.push(Sent::DisplayReady(SURFACE));
    assert_eq!(host.sent()?, shown);
    Ok(())
}

#[test]
fn a_surface_requested_while_the_host_surface_exists_is_shown_at_once() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    assert_eq!(host.sent()?, []);
    host.execute(create(SURFACE))?;
    let square = laid_out(SURFACE, PixelScale::SQUARE, SIDE, SIDE);
    assert_eq!(host.sent()?, showing(SURFACE, Density::ONE, square));
    Ok(())
}

#[test]
fn a_surface_that_is_not_a_window_is_configured_without_a_window_state() -> Result<(), TestError> {
    let mut host = displayed(display(Density::ONE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let lock = Role::Lock {
        output: OutputId(0),
    };
    host.execute(create_as(SURFACE, lock))?;
    let configured = SurfaceEvent::Configured {
        width: Some(SIDE.dp()),
        height: Some(SIDE.dp()),
        token: None,
        window: None,
    };
    let square = [
        Sent::Surface(SURFACE, SurfaceEvent::ScaleChanged(PixelScale::SQUARE)),
        Sent::Surface(SURFACE, configured),
    ];
    assert_eq!(host.sent()?, showing(SURFACE, Density::ONE, square));
    Ok(())
}

#[test]
fn a_destroy_returns_at_once_while_no_surface_is_shown() -> Result<(), TestError> {
    let mut idle = displayed(display(Density::ONE))?;
    idle.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let waiter = idle.destroyed()?;
    assert!(idle.destroy_returned(&waiter));

    let mut requested = displayed(display(Density::ONE))?;
    requested.execute(create(SURFACE))?;
    let waiter = requested.destroyed()?;
    assert_eq!(requested.sent()?, []);
    assert!(requested.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn destroying_a_shown_surface_reports_the_lost_window_and_returns_after_the_release()
-> Result<(), TestError> {
    let mut unreleased = shown()?;
    let waiter = unreleased.destroyed()?;
    unreleased.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    assert!(!unreleased.destroy_returned(&waiter));

    let mut host = shown()?;
    let waiter = host.destroyed()?;
    host.frame()?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    let lost = [
        Sent::Surface(SURFACE, SurfaceEvent::WindowLost),
        Sent::Detach(SURFACE),
    ];
    assert_eq!(host.sent()?, lost);
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn a_window_created_after_destroying_the_surface_shows_the_same_surface_again()
-> Result<(), TestError> {
    let mut host = shown()?;
    let _returned_after_the_release = host.destroyed()?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let mut sent = vec![
        Sent::Surface(SURFACE, SurfaceEvent::WindowLost),
        Sent::Detach(SURFACE),
    ];
    let square = laid_out(SURFACE, PixelScale::SQUARE, SIDE, SIDE);
    sent.extend(showing(SURFACE, Density::ONE, square));
    assert_eq!(host.sent()?, sent);
    Ok(())
}

#[test]
fn a_surface_released_while_its_window_is_lost_stays_open_for_the_next_window()
-> Result<(), TestError> {
    let mut host = shown()?;
    let waiter = host.destroyed()?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let _lost_and_shown_again = host.sent()?;
    host.request(PlatformRequest::FrameDemand(SURFACE, FrameDemand::Wanted))?;
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    assert_eq!(host.sent()?, [Sent::Detach(SURFACE)]);
    host.execute(SurfaceRequest::Release(SURFACE))?;
    let second = host.execute(SurfaceRequest::Release(SURFACE));
    assert!(matches!(second, Err(AospError::UnknownSurface(SURFACE))));
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn a_surface_closed_while_its_window_is_lost_ends_with_the_release() -> Result<(), TestError> {
    let mut host = shown()?;
    let waiter = host.destroyed()?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE))?;
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    let second = host.execute(SurfaceRequest::Release(SURFACE));
    assert!(matches!(second, Err(AospError::UnknownSurface(SURFACE))));
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn a_destroy_while_the_surface_closes_returns_after_its_release() -> Result<(), TestError> {
    let mut unreleased = shown()?;
    unreleased.execute(SurfaceRequest::Destroy(SURFACE))?;
    let waiter = unreleased.destroyed()?;
    assert!(!unreleased.destroy_returned(&waiter));

    let mut host = shown()?;
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    let waiter = host.destroyed()?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    assert_eq!(host.sent()?, [Sent::Detach(SURFACE)]);
    assert!(host.destroy_returned(&waiter));
    Ok(())
}

#[test]
fn a_surface_created_again_while_the_host_surface_lives_is_shown_again() -> Result<(), TestError> {
    let mut host = shown()?;
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    host.execute(SurfaceRequest::Release(SURFACE))?;
    let again = SurfaceId::numbered(2);
    host.execute(create(again))?;
    let mut shown = vec![Sent::Detach(SURFACE)];
    let square = laid_out(again, PixelScale::SQUARE, SIDE, SIDE);
    shown.extend(showing(again, Density::ONE, square));
    assert_eq!(host.sent()?, shown);
    Ok(())
}

#[test]
fn a_motion_produces_device_events_only_on_a_shown_surface() -> Result<(), TestError> {
    let corner = || MotionEvent::touch(0, down(0, finger(0, 0.0, 0.0)));
    let mut idle = displayed(display(Density::ONE))?;
    idle.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    idle.motion(corner())?;
    assert_eq!(idle.sent()?, []);

    let mut requested = displayed(display(Density::ONE))?;
    requested.execute(create(SURFACE))?;
    requested.motion(corner())?;
    assert_eq!(requested.sent()?, []);

    let mut host = shown()?;
    host.motion(corner())?;
    let sent = host.sent()?;
    assert!(matches!(
        sent.as_slice(),
        [Sent::Device(DeviceEvent::TouchDown {
            surface: SURFACE,
            ..
        })]
    ));
    Ok(())
}

#[test]
fn a_cursor_request_for_a_mouse_over_the_surface_lets_the_run_go_on() -> Result<(), TestError> {
    let mut host = shown()?;
    host.motion(mouse(MouseAction::Move(hovering(10.0, 10.0))))?;
    let cursor = InputRequest::SetCursor(MOUSE, Cursor::Pointer);
    host.request(PlatformRequest::Input(cursor))?;
    host.frame()?;
    let entered = DeviceEvent::PointerEnter {
        pointer: MOUSE,
        surface: SURFACE,
        at: Point::new(10.dp(), 10.dp()),
    };
    assert_eq!(
        host.sent()?,
        [Sent::Device(entered), Sent::DisplayReady(SURFACE)]
    );
    Ok(())
}

#[test]
fn a_second_surface_is_refused_as_the_screen_already_shows_the_first() -> Result<(), TestError> {
    let mut host = shown()?;
    host.execute(create(SURFACE_2))?;
    let refusal = CreateRefusal::OutputOccupied {
        output: MAIN_SCREEN,
        shown: SURFACE,
    };
    assert_eq!(host.sent()?, [Sent::CreateRefused(SURFACE_2, refusal)]);
    host.execute(SurfaceRequest::Destroy(SURFACE))?;
    assert_eq!(host.sent()?, [Sent::Detach(SURFACE)]);
    Ok(())
}

#[test]
fn requests_for_a_refused_surface_sent_before_its_refusal_arrived_leave_the_first_shown()
-> Result<(), TestError> {
    let mut host = shown()?;
    host.execute(create(SURFACE_2))?;
    let _refused = host.sent()?;
    host.request(PlatformRequest::FrameDemand(SURFACE_2, FrameDemand::Wanted))?;
    host.execute(SurfaceRequest::DetachWindow(SURFACE_2))?;
    host.execute(SurfaceRequest::Release(SURFACE_2))?;
    host.execute(SurfaceRequest::Destroy(SURFACE_2))?;
    host.frame()?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(SURFACE)]);
    Ok(())
}

#[test]
fn a_refused_surface_is_unknown_once_its_destroy_arrived() -> Result<(), TestError> {
    let mut host = shown()?;
    host.execute(create(SURFACE_2))?;
    host.execute(SurfaceRequest::Destroy(SURFACE_2))?;
    assert!(matches!(
        host.execute(SurfaceRequest::Release(SURFACE_2)),
        Err(AospError::UnknownSurface(SURFACE_2))
    ));
    Ok(())
}

#[test]
fn a_second_host_surface_fails() -> Result<(), TestError> {
    let mut host = shown()?;
    assert!(matches!(
        host.created(window(&DisplaySurface::new(SIDE, SIDE))),
        Err(AospError::SecondWindow(MAIN_SCREEN))
    ));
    Ok(())
}

#[test]
fn a_destroy_or_a_release_of_another_surface_fails() -> Result<(), TestError> {
    let mut idle = displayed(display(Density::ONE))?;
    assert!(matches!(
        idle.execute(SurfaceRequest::Destroy(SURFACE)),
        Err(AospError::UnknownSurface(SURFACE))
    ));

    let mut host = shown()?;
    assert!(matches!(
        host.execute(SurfaceRequest::Destroy(SurfaceId::numbered(2))),
        Err(AospError::UnknownSurface(SURFACE_2))
    ));
    assert!(matches!(
        host.execute(SurfaceRequest::Release(SurfaceId::numbered(2))),
        Err(AospError::UnknownSurface(SURFACE_2))
    ));
    assert_eq!(host.sent()?, []);
    Ok(())
}

#[test]
fn a_run_inside_serve_reports_the_host_and_ends_with_its_requests() -> Result<(), TestError> {
    let (host, screen, timeline) = timeline_host(REFRESH)?;
    screen.surface_created(window(&DisplaySurface::new(SIDE, SIDE)));
    timeline.frame(2 * REFRESH);
    let (requests, received) = mailbox();
    requests.push(PlatformRequest::Surface(create(SURFACE)))?;
    drop(requests);
    let (reports, sent) = reports();
    host.clone().serve(|link| {
        link.serve(PlatformLinks {
            reports,
            requests: received,
        })
    })??;
    let mut reported = started(settings(ColorScheme::Light));
    let square = laid_out(SURFACE, PixelScale::SQUARE, SIDE, SIDE);
    reported.extend(showing(SURFACE, Density::ONE, square));
    assert_eq!(sent.take_arrived()?, reported);
    assert!(matches!(
        host.serve(|_link| ()),
        Err(AospError::HostAlreadyServed)
    ));
    Ok(())
}

#[test]
fn the_run_reads_a_frame_time_once_it_handles_that_frame() -> Result<(), TestError> {
    let start = Duration::from_millis(2000);
    let at = Duration::from_millis(2033);
    let (host, _main, timeline) = timeline_host(start)?;
    timeline.frame(at);
    let (requests, received) = mailbox();
    drop(requests);
    let (reports, _sent) = reports();
    let times = host.serve(|link| {
        let clock = link.start_clock()?;
        let before = clock.now();
        let served = link.serve(PlatformLinks {
            reports,
            requests: received,
        });
        served.map(|()| (before, clock.now()))
    })??;
    assert_eq!(times, (start, at));
    Ok(())
}

#[test]
fn a_frame_timeline_cannot_start_at_zero() {
    assert!(matches!(
        timeline_host(Duration::ZERO),
        Err(AospError::TimelineStartsAtZero)
    ));
}

#[test]
fn a_configuration_change_reaches_the_runtime_as_settings() -> Result<(), TestError> {
    let (host, _main) = host_with(configuration(ColorScheme::Light))?;
    host.configuration_changed(configuration(ColorScheme::Dark));
    let mut reported = started(settings(ColorScheme::Light));
    reported.extend(settings(ColorScheme::Dark));
    assert_eq!(served(host, [])?, reported);
    Ok(())
}

#[test]
fn a_configuration_without_a_text_scaling_reports_every_other_setting() -> Result<(), TestError> {
    let (host, _main) = host_with(HostConfiguration {
        text_scaling: None,
        ..configuration(ColorScheme::Light)
    })?;
    let reported = started(
        settings(ColorScheme::Light)
            .into_iter()
            .filter(|sent| !matches!(sent, Sent::Settings(SettingsEvent::TextScaling(_)))),
    );
    assert_eq!(served(host, [])?, reported);
    Ok(())
}

#[test]
fn a_configuration_without_gestures_reports_every_other_setting() -> Result<(), TestError> {
    let (host, _main) = host_with(HostConfiguration {
        gestures: None,
        ..configuration(ColorScheme::Light)
    })?;
    let reported = started(
        settings(ColorScheme::Light)
            .into_iter()
            .filter(|sent| !matches!(sent, Sent::Settings(SettingsEvent::Gestures(_)))),
    );
    assert_eq!(served(host, [])?, reported);
    Ok(())
}

#[test]
fn an_animation_speed_change_during_a_run_sends_the_speed_and_the_motion_with_the_color_scheme()
-> Result<(), TestError> {
    let (host, _main) = host_with(configuration(ColorScheme::Dark))?;
    let speed = AnimationSpeed::Rate(PlaybackRate::ONE);
    host.animation_speed_changed(speed);
    let mut reported = started(settings(ColorScheme::Dark));
    reported.extend(
        [
            appearance(ColorScheme::Dark, MotionPreference::Full),
            SettingsEvent::AnimationSpeed(speed),
        ]
        .map(Sent::Settings),
    );
    assert_eq!(served(host, [])?, reported);
    Ok(())
}

#[test]
fn a_display_frame_makes_the_shown_surface_ready() -> Result<(), TestError> {
    let mut host = shown()?;
    host.handle(HostMessage::DisplayFrame)?;
    assert_eq!(host.sent()?, [Sent::DisplayReady(SURFACE)]);
    Ok(())
}

#[test]
fn a_failure_sent_to_the_host_ends_its_messages() -> Result<(), TestError> {
    let mut host = shown()?;
    assert!(matches!(
        host.handle(HostMessage::Failed(AospError::SecondWindow(MAIN_SCREEN))),
        Err(AospError::SecondWindow(MAIN_SCREEN))
    ));
    Ok(())
}

fn presentation_of_the_attached_window(presentation: Presentation) -> Result<Vec<Sent>, TestError> {
    let (mut reports, _sent) = reports();
    let (attached, presentations) = mailbox();
    let frame = FrameTime {
        presentation: REFRESH,
        ..FrameTime::default()
    };
    reports.renderer =
        attached.outlet(
            move |attachment: SurfaceAttachment<NativeWindow, _>| match attachment {
                SurfaceAttachment::Attach(attach) => {
                    Sent::Presenting(attach.control.presentation_time(&frame))
                }
                SurfaceAttachment::Control { message, .. } => match message {},
                SurfaceAttachment::Detach(surface) => Sent::Detach(surface),
            },
        );
    let (requests, received) = mailbox();
    let added = AddedScreens::new(display(Density::ONE));
    let mut state = HostState::new(presentation, added, || {});
    state.screens.admit_added(&reports);
    let window = HostWindow::display_timed(window(&DisplaySurface::new(SIDE, SIDE)));
    let created = HostMessage::Screen(MAIN_SCREEN, ScreenMessage::SurfaceCreated(window));
    let _requests_open = state.handle(created, &received, &reports)?;
    requests.push(PlatformRequest::Surface(create(SURFACE)))?;
    let _requests_open = state.handle(HostMessage::Requests, &received, &reports)?;
    Ok(presentations.take_arrived()?)
}

#[test]
fn the_attached_window_presents_at_frame_times_only_on_a_frame_timeline() -> Result<(), TestError> {
    assert_eq!(
        presentation_of_the_attached_window(Presentation::AtFrameTime)?,
        [Sent::Presenting(Some(REFRESH))]
    );
    assert_eq!(
        presentation_of_the_attached_window(Presentation::AtOnce)?,
        [Sent::Presenting(None)]
    );
    Ok(())
}
