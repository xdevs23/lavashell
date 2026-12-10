// SPDX-License-Identifier: GPL-3.0-only
use super::super::{HOST_ANIMATION_SPEED, REFRESH, configuration, display, window};
use super::{CAR_REFRESH, car_display};
use crate::host::{AospError, AospHostError};
use crate::tests::simulated::{
    AospBackend, AospHost, DisplaySurface, FrameTimeline, HostLink, HostScreen, NativeWindow, SIDE,
};
use crate::tests::{TestError, warnings};
use lavashell_core::frame::{FrameDemand, FrameDueTimes};
use lavashell_core::platform::ColorScheme;
use lavashell_core::prelude::{Density, DpExt};
use lavashell_core::ui::Ui;
use lavashell_platform::{
    Backend, Capability, Connection, HostFacts, Platform, PlatformLinks, Reports,
};
use lavashell_runtime::window::Window;
use lavashell_runtime::{App, RunError, SetupError};
use lavashell_store::Store;
use lavashell_test_platform_stand_ins::NoBackend;
use std::collections::BTreeSet;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

type UnstartedBackend =
    NoBackend<<AospBackend as Backend>::Surface, <AospBackend as Backend>::Streams>;

struct RuntimeAosp(HostLink);

impl Platform for RuntimeAosp {
    type Setup = HostLink;
    type Error = AospError;
    type Backend = UnstartedBackend;
    type Control = NativeWindow;

    fn connect(link: HostLink) -> Result<Connection<Self>, AospError> {
        Ok(Connection {
            host: HostFacts {
                outputs: vec![link.main_screen()],
                reports_presentation: false,
            },
            clock: link.start_clock()?,
            backend: None,
            cache_directory: None,
            platform: Self(link),
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn frame_work_hints(&self) -> Option<std::sync::Arc<dyn lavashell_platform::FrameWorkHints>> {
        None
    }

    fn serve(self, links: PlatformLinks<NativeWindow, UnstartedBackend>) -> Result<(), AospError> {
        let PlatformLinks { reports, requests } = links;
        let Reports {
            view,
            scheduler,
            renderer,
            streams,
            clock,
        } = reports;
        let reports = Reports {
            view,
            scheduler,
            renderer,
            streams,
            clock,
        };
        self.0.serve(PlatformLinks { reports, requests }, None)
    }
}

#[derive(Debug, thiserror::Error)]
enum DriveError {
    #[error("the views of the run were gone after {0:?}")]
    ViewsGone(Vec<Seen>),
    #[error("the car window was gone before it asked for a frame")]
    NoFrameWanted,
}

#[derive(Debug, thiserror::Error)]
enum InRuntimeError {
    #[error(transparent)]
    Host(#[from] TestError),
    #[error("the AOSP host of the test failed")]
    Serve(#[from] AospHostError),
    #[error("the app of the test could not add a window")]
    Setup(#[from] SetupError),
    #[error("the run of the test failed")]
    Run(#[from] RunError<RuntimeAosp>),
    #[error("the thread that drives the screens failed")]
    Drive(#[from] DriveError),
    #[error("the thread that drives the screens panicked")]
    DriverPanicked,
    #[error("the run of the test never started")]
    NotRun,
}

impl From<AospError> for InRuntimeError {
    fn from(error: AospError) -> Self {
        Self::Host(error.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ScreenName {
    Phone,
    Car,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Seen {
    Composed(ScreenName, Density),
    Closed(ScreenName),
}

struct ViewOn {
    screen: ScreenName,
    seen: mpsc::Sender<Seen>,
}

impl ViewOn {
    fn compose(&self, ui: &Ui) {
        let composed = Seen::Composed(self.screen, ui.viewport().density);
        let _driver_may_have_left = self.seen.send(composed);
    }
}

impl Drop for ViewOn {
    fn drop(&mut self) {
        let _driver_may_have_left = self.seen.send(Seen::Closed(self.screen));
    }
}

fn observed_window(
    app: &mut App,
    window: Window,
    screen: ScreenName,
    seen: mpsc::Sender<Seen>,
) -> Result<(), SetupError> {
    let view = ViewOn { screen, seen };
    app.window(window.size(SIDE.dp(), SIDE.dp()), move |ui| {
        view.compose(ui);
    })
}

fn seen_until(
    seen: &mpsc::Receiver<Seen>,
    awaited: impl Fn(&Seen) -> bool,
) -> Result<(Vec<Seen>, Seen), DriveError> {
    let mut before = Vec::new();
    for event in seen {
        if awaited(&event) {
            return Ok((before, event));
        }
        before.push(event);
    }
    Err(DriveError::ViewsGone(before))
}

struct Observed {
    before_car_composed: Vec<Seen>,
    car_composed: Seen,
    until_car_closed: Vec<Seen>,
    after_phone_dropped: Vec<Seen>,
}

struct CarTiming {
    due_times: FrameDueTimes,
    first_due: Duration,
}

fn drive(
    phone: HostScreen,
    car: HostScreen,
    car_timing: &CarTiming,
    timeline: &FrameTimeline,
    seen: &mpsc::Receiver<Seen>,
) -> Result<Observed, DriveError> {
    phone.surface_created(window(&DisplaySurface::new(SIDE, SIDE)));
    let (demands, demanded) = mpsc::channel();
    car.app_timed_surface_created(
        window(&DisplaySurface::new(SIDE, SIDE / 2)),
        car_timing.due_times,
        move |demand| {
            let _driver_may_have_left = demands.send(demand);
        },
    );
    let _car_surface_is_shown = (demanded.iter())
        .find(|demand| *demand == FrameDemand::Wanted)
        .ok_or(DriveError::NoFrameWanted)?;
    timeline.frame(car_timing.first_due);
    car.display_ready();
    let (before_car_composed, car_composed) = seen_until(seen, |event| {
        matches!(event, Seen::Composed(ScreenName::Car, _))
    })?;
    drop(car);
    let (until_car_closed, _car_closed) =
        seen_until(seen, |event| *event == Seen::Closed(ScreenName::Car))?;
    drop(phone);
    Ok(Observed {
        before_car_composed,
        car_composed,
        until_car_closed,
        after_phone_dropped: seen.iter().collect(),
    })
}

fn run_phone_and_car(car_timing: CarTiming) -> Result<Observed, InRuntimeError> {
    let (host, phone, timeline) = AospHost::with_frame_timeline(
        display(Density::ONE),
        configuration(ColorScheme::Light),
        HOST_ANIMATION_SPEED,
        REFRESH,
    )?;
    let car = host.add_screen(car_display()?)?;
    let (sender, seen) = mpsc::channel();
    let mut app = App::new();
    let phone_window = Window::new("phone", "test.phone");
    observed_window(&mut app, phone_window, ScreenName::Phone, sender.clone())?;
    let car_window = Window::new("car", "test.car").fullscreen_on(car.output());
    observed_window(&mut app, car_window, ScreenName::Car, sender)?;
    let driver = thread::spawn(move || drive(phone, car, &car_timing, &timeline, &seen));
    let ran = host.serve(|link| {
        lavashell_runtime::run::<RuntimeAosp>(app, Store::default(), |_no_painter_reads_it| link)
    })?;
    let observed = driver
        .join()
        .map_err(|_panic| InRuntimeError::DriverPanicked)?;
    ran?;
    Ok(observed?)
}

#[test]
fn the_runtime_closes_the_window_of_a_dropped_screen_while_the_phone_window_stays_open()
-> Result<(), InRuntimeError> {
    let first_due = REFRESH + CAR_REFRESH;
    let car_timing = CarTiming {
        due_times: FrameDueTimes::new(CAR_REFRESH, first_due).map_err(TestError::from)?,
        first_due,
    };
    let car_composed = Seen::Composed(ScreenName::Car, car_display()?.density);
    let mut ran = None;
    let warned = warnings(|| {
        ran = Some(run_phone_and_car(car_timing));
        Ok(())
    })?;
    let Observed {
        before_car_composed,
        car_composed: first_car_composed,
        until_car_closed,
        after_phone_dropped,
    } = ran.ok_or(InRuntimeError::NotRun)??;
    let phone_composed = Seen::Composed(ScreenName::Phone, Density::ONE);
    assert!(
        (before_car_composed.iter()).all(|seen| *seen == phone_composed),
        "{before_car_composed:?}"
    );
    assert_eq!(first_car_composed, car_composed);
    assert!(
        (until_car_closed.iter()).all(|seen| [phone_composed, car_composed].contains(seen)),
        "{until_car_closed:?}"
    );
    assert!(
        after_phone_dropped.contains(&Seen::Closed(ScreenName::Phone)),
        "{after_phone_dropped:?}"
    );
    assert_eq!(warned, Vec::<String>::new());
    Ok(())
}
