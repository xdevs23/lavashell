// SPDX-License-Identifier: GPL-3.0-only
mod error;
mod frame_times;
pub(crate) mod host_window;
pub(crate) mod monotonic_clock;
pub(crate) mod surface;
mod surface_in_window;
mod watches;

pub use error::AospError;
pub use watches::WatchError;

#[cfg(target_os = "android")]
use crate::display_frames::DisplayFrames;
use crate::input::{MotionEvent, MotionTranslator};
use crate::layout_size::LayoutSize;
use crate::native_window::{NativeWindow, Presentation};
use crate::output::{HostDisplay, report_added, report_display};
use crate::platform::AospBackend;
use crate::settings::{HostConfiguration, ReportedSettings};
use crate::streams::AospStreams;
use frame_times::FrameTimes;
use host_window::HostWindow;
use lavashell_actor::{Clock, Closed, SteppedClock, lock_ignoring_poison, lock_unpoisoned};
use lavashell_core::frame::{FrameDemand, FrameDueTimes};
use lavashell_core::platform::AnimationSpeed;
use lavashell_core::units::Density;
use lavashell_platform::{InputRequest, PlatformLinks, PlatformRequest, Reports, StreamTask};
use lavashell_renderer::Painter;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use surface::HostSurface;
use watches::HostWatches;

pub(crate) type AospReports = Reports<NativeWindow, AospBackend>;
pub(crate) type AospLinks = PlatformLinks<NativeWindow, AospBackend>;

pub(crate) enum HostMessage {
    SurfaceCreated(HostWindow),
    SurfaceChanged,
    SurfaceDestroyed(mpsc::SyncSender<()>),
    TimelineFrame { clock: SteppedClock, at: Duration },
    DisplayFrame,
    Failed(AospError),
    Motion(MotionEvent),
    DisplayChanged(HostDisplay),
    ConfigurationChanged(HostConfiguration),
    AnimationSpeedChanged(AnimationSpeed),
    LayoutSize(Option<LayoutSize>),
    Requests,
    Streams(StreamTask<AospStreams>),
    WatchesEnded,
}

struct HostStart {
    messages: mpsc::Receiver<HostMessage>,
    display: HostDisplay,
    configuration: HostConfiguration,
    animation_speed: AnimationSpeed,
}

pub struct HostLink {
    start: HostStart,
    channel: Arc<Channel>,
}

struct AwaitingRunEnd {
    messages: mpsc::Receiver<HostMessage>,
    destroying: Vec<mpsc::SyncSender<()>>,
}

impl HostLink {
    pub(crate) fn start_clock(&self) -> Result<Arc<dyn Clock>, AospError> {
        self.channel.frames.start_clock()
    }

    #[cfg(target_os = "android")]
    pub(crate) fn start_display_frames(&self) -> Result<Option<DisplayFrames>, AospError> {
        self.channel.frames.start(&self.channel.sender)
    }

    pub(crate) fn serve(self, links: AospLinks) -> Result<(), AospError> {
        let Self { start, channel } = self;
        let HostStart {
            messages,
            display,
            configuration,
            animation_speed,
        } = start;
        let PlatformLinks { reports, requests } = links;
        let poller_ended = channel.sender.clone();
        let mut state = HostState::new(display.density, channel.frames.presentation(), move || {
            let _ended_run_reads_nothing = poller_ended.send(HostMessage::WatchesEnded);
        });
        report_added(display, &reports);
        state
            .settings
            .report_start(configuration, animation_speed, &reports);
        let wake = channel.sender.clone();
        requests.on_arrival(move || {
            let _ended_platform_reads_nothing = wake.send(HostMessage::Requests);
        });
        let served = execute_messages(&messages, &requests, &reports, &mut state);
        let awaiting = AwaitingRunEnd {
            messages,
            destroying: state.surface.into_destroying(),
        };
        let kept =
            lock_unpoisoned(&channel.awaiting_run_end).map(|mut slot| *slot = Some(awaiting));
        served.and(kept.map_err(AospError::from))
    }
}

fn execute_messages(
    messages: &mpsc::Receiver<HostMessage>,
    requests: &lavashell_actor::Receiver<PlatformRequest>,
    reports: &AospReports,
    state: &mut HostState,
) -> Result<(), AospError> {
    for message in messages {
        if state.handle(message, requests, reports)?.is_break() {
            break;
        }
    }
    Ok(())
}

pub(crate) struct HostState {
    pub(crate) surface: HostSurface,
    watches: HostWatches,
    translator: MotionTranslator,
    settings: ReportedSettings,
}

impl HostState {
    pub(crate) fn new(
        density: Density,
        presentation: Presentation,
        watches_ended: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            surface: HostSurface::new(density, presentation),
            watches: HostWatches::new(watches_ended),
            translator: MotionTranslator::default(),
            settings: ReportedSettings::default(),
        }
    }

    pub(crate) fn handle(
        &mut self,
        message: HostMessage,
        requests: &lavashell_actor::Receiver<PlatformRequest>,
        reports: &AospReports,
    ) -> Result<ControlFlow<()>, AospError> {
        let surface = &mut self.surface;
        match message {
            HostMessage::Requests => return self.execute_arrived(requests, reports),
            HostMessage::SurfaceCreated(window) => {
                surface.created(window, reports)?;
            }
            HostMessage::SurfaceChanged => surface.changed(reports)?,
            HostMessage::SurfaceDestroyed(retired) => surface.destroyed(retired, reports),
            HostMessage::TimelineFrame { clock, at } => {
                clock.advance_to(at);
                surface.frame(reports);
            }
            HostMessage::DisplayFrame => surface.frame(reports),
            HostMessage::Failed(error) => return Err(error),
            HostMessage::Motion(event) => {
                (self.translator).report(event, surface.input_target(), reports);
            }
            HostMessage::DisplayChanged(display) => {
                report_display(display, reports);
                surface.change_density(display.density, reports)?;
            }
            HostMessage::LayoutSize(size) => surface.change_layout_size(size, reports)?,
            HostMessage::ConfigurationChanged(configuration) => {
                (self.settings).report_configuration(configuration, reports);
            }
            HostMessage::AnimationSpeedChanged(animation_speed) => {
                (self.settings).report_animation_speed(animation_speed, reports);
            }
            HostMessage::Streams(task) => reports.run_on_streams(task),
            HostMessage::WatchesEnded => self.watches.join_ended_poller()?,
        }
        Ok(ControlFlow::Continue(()))
    }

    fn execute_arrived(
        &mut self,
        requests: &lavashell_actor::Receiver<PlatformRequest>,
        reports: &AospReports,
    ) -> Result<ControlFlow<()>, AospError> {
        loop {
            match requests.take_arrived() {
                Ok(arrived) if arrived.is_empty() => return Ok(ControlFlow::Continue(())),
                Ok(arrived) => {
                    for request in arrived {
                        self.execute(request, reports)?;
                    }
                }
                Err(Closed) => return Ok(ControlFlow::Break(())),
            }
        }
    }

    fn execute(
        &mut self,
        request: PlatformRequest,
        reports: &AospReports,
    ) -> Result<(), AospError> {
        match request {
            PlatformRequest::Surface(request) => self.surface.execute(request, reports),
            PlatformRequest::Watch(request) => Ok(self.watches.execute(request, reports)?),
            PlatformRequest::Input(InputRequest::SetCursor(..)) => Ok(()),
            PlatformRequest::FrameDemand(surface, demand) => {
                self.surface.report_frame_demand(surface, demand)
            }
            unsupported => Err(AospError::Unsupported(Box::new(unsupported))),
        }
    }
}

struct Served(Arc<Channel>);

impl Drop for Served {
    fn drop(&mut self) {
        let awaiting = lock_ignoring_poison(&self.0.awaiting_run_end).take();
        if let Some(AwaitingRunEnd {
            messages,
            destroying,
        }) = awaiting
        {
            drop(messages);
            for retired in destroying {
                let _retiring_caller_may_have_left = retired.send(());
            }
        }
    }
}

struct Channel {
    sender: mpsc::Sender<HostMessage>,
    frames: FrameTimes,
    unserved: Mutex<Option<HostStart>>,
    awaiting_run_end: Mutex<Option<AwaitingRunEnd>>,
}

#[derive(Clone)]
pub struct AospHost(Arc<Channel>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the run that was started inside `AospHost::serve` has ended")]
pub struct RunEnded;

pub struct FrameTimeline {
    clock: SteppedClock,
    sender: mpsc::Sender<HostMessage>,
}

impl FrameTimeline {
    pub fn frame(&self, at: Duration) {
        let clock = self.clock.clone();
        let _ended_run_reads_nothing = self.sender.send(HostMessage::TimelineFrame { clock, at });
    }
}

impl AospHost {
    #[must_use]
    pub fn new(
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
    ) -> Self {
        let (sender, messages) = mpsc::channel();
        let frames = FrameTimes::Display;
        Self::on_channel(
            sender,
            messages,
            display,
            configuration,
            animation_speed,
            frames,
        )
    }

    pub fn with_frame_timeline(
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
        start: Duration,
    ) -> Result<(Self, FrameTimeline), AospError> {
        if start.is_zero() {
            return Err(AospError::TimelineStartsAtZero);
        }
        let (sender, messages) = mpsc::channel();
        let clock = SteppedClock::starting_at(start);
        let timeline = FrameTimeline {
            clock: clock.clone(),
            sender: sender.clone(),
        };
        let frames = FrameTimes::Timeline(clock);
        let host = Self::on_channel(
            sender,
            messages,
            display,
            configuration,
            animation_speed,
            frames,
        );
        Ok((host, timeline))
    }

    fn on_channel(
        sender: mpsc::Sender<HostMessage>,
        messages: mpsc::Receiver<HostMessage>,
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
        frames: FrameTimes,
    ) -> Self {
        Self(Arc::new(Channel {
            sender,
            frames,
            unserved: Mutex::new(Some(HostStart {
                messages,
                display,
                configuration,
                animation_speed,
            })),
            awaiting_run_end: Mutex::new(None),
        }))
    }

    pub fn serve<T>(self, run: impl FnOnce(HostLink) -> T) -> Result<T, AospError> {
        let start =
            (lock_unpoisoned(&self.0.unserved)?.take()).ok_or(AospError::HostAlreadyServed)?;
        let _awaiting_messages_end_on_drop = Served(Arc::clone(&self.0));
        Ok(run(HostLink {
            start,
            channel: self.0,
        }))
    }

    pub fn surface_created(&self, window: NativeWindow) {
        let window = HostWindow::display_timed(window);
        self.send(HostMessage::SurfaceCreated(window));
    }

    pub fn app_timed_surface_created(
        &self,
        window: NativeWindow,
        due_times: FrameDueTimes,
        on_frame_demand: impl Fn(FrameDemand) + Send + 'static,
    ) {
        let window = HostWindow::app_timed(window, due_times, on_frame_demand);
        self.send(HostMessage::SurfaceCreated(window));
    }

    pub fn surface_changed(&self) {
        self.send(HostMessage::SurfaceChanged);
    }

    pub fn surface_destroyed(&self) {
        let (retired, waiter) = mpsc::sync_channel(1);
        self.send(HostMessage::SurfaceDestroyed(retired));
        let _retired_or_ended = waiter.recv();
    }

    pub fn display_changed(&self, display: HostDisplay) {
        self.send(HostMessage::DisplayChanged(display));
    }

    pub fn set_layout_size(&self, size: Option<LayoutSize>) {
        self.send(HostMessage::LayoutSize(size));
    }

    pub fn configuration_changed(&self, configuration: HostConfiguration) {
        self.send(HostMessage::ConfigurationChanged(configuration));
    }

    pub fn animation_speed_changed(&self, animation_speed: AnimationSpeed) {
        self.send(HostMessage::AnimationSpeedChanged(animation_speed));
    }

    pub fn motion(&self, event: MotionEvent) {
        self.send(HostMessage::Motion(event));
    }

    pub fn run_on_streams<T: Send + 'static>(
        &self,
        task: impl FnOnce(&mut AospStreams, &Painter) -> T + Send + 'static,
    ) -> Result<T, RunEnded> {
        let (reply, result) = mpsc::sync_channel(1);
        let task: StreamTask<AospStreams> = Box::new(move |streams, painter| {
            let _caller_left = reply.send(task(streams, painter));
        });
        self.send(HostMessage::Streams(task));
        result.recv().map_err(|mpsc::RecvError| RunEnded)
    }

    fn send(&self, message: HostMessage) {
        let _ended_run_reads_nothing = self.0.sender.send(message);
    }
}
