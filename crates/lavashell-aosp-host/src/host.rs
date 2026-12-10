// SPDX-License-Identifier: GPL-3.0-only
pub(crate) mod accessible_tree;
pub(crate) mod added_screens;
pub(crate) mod arrivals;
mod clip_transfers;
mod clipboard;
mod display_frame_delivery;
pub(crate) mod edited_field;
mod error;
mod frame_times;
pub(crate) mod host_window;
pub(crate) mod pipes;
mod screen;
mod screen_drags;
mod screen_keyboard;
pub(crate) mod screens;
mod served_capabilities;
pub(crate) mod served_screen;
mod shown_pointer_icon;
mod surface_followers;
mod surface_in_window;
mod watches;
pub(crate) mod window_timing;

pub use display_frame_delivery::DisplayFrameDelivery;
pub use error::{AospError, AospHostError};
pub use pipes::PipeError;
pub use screen::HostScreen;
pub(crate) use screen::ScreenMessage;
pub(crate) use screen_drags::{DragMessage, DragPipesMessage};
pub use watches::WatchError;

use crate::display_frame_requests::DisplayFrameRequests;
use crate::drawn_families::DrawnFamilies;
use crate::input::{MotionEvent, TouchSeats};
use crate::key_input::KeyInput;
use crate::native_api::NativeApi;
use crate::native_window::{NativeWindow, Presentation};
use crate::output::HostDisplay;
use crate::presentation_timing::PresentationTiming;
use crate::scroll_factors::ScrollFactors;
use crate::settings::{HostConfiguration, apply_configuration, report_animation_speed};
use crate::streams::AospStreams;
use added_screens::AddedScreens;
use clipboard::{ClipboardMessage, HostClipboard};
use frame_times::FrameTimes;
use lavashell_actor::{Clock, Closed, SteppedClock, lock_ignoring_poison, lock_unpoisoned};
use lavashell_core::platform::AnimationSpeed;
use lavashell_core::surface::SurfaceId;
use lavashell_draw_fonts::FontSource;
use lavashell_platform::{
    Capability, DisplayFrameTiming, InputRequest, InputSerials, OutputId, PlatformLinks,
    PlatformRequest, Reports, StreamTask,
};
use lavashell_renderer::Painter;
use lavashell_renderer_vulkan::VulkanBackend;
use lavashell_store::Store;
use screen_drags::HostDrags;
use screens::Screens;
use served_capabilities::served_capabilities;
use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use watches::HostWatches;
use window_timing::WindowTiming;

pub type AospBackend<P> = VulkanBackend<<P as NativeApi>::Presentation, AospStreams<P>>;
pub type AospLinks<P> = PlatformLinks<NativeWindow<P>, AospBackend<P>>;
pub(crate) type AospReports<P> = Reports<NativeWindow<P>, AospBackend<P>>;

#[must_use]
pub fn aosp_backend<P: NativeApi>(
    presentation: P::Presentation,
    registered: Arc<Store>,
) -> AospBackend<P> {
    VulkanBackend::new(presentation, registered, AospStreams::new)
}

pub(crate) enum HostMessage<P: NativeApi> {
    ScreensAdded,
    ScreenRemoved(OutputId),
    Screen(OutputId, ScreenMessage<P>),
    Motion(OutputId, MotionEvent),
    Key(OutputId, KeyInput),
    TimelineFrame {
        clock: SteppedClock,
        at: Duration,
    },
    DisplayFrame {
        requested: BTreeSet<SurfaceId>,
        timing: Option<DisplayFrameTiming>,
    },
    Failed(AospError),
    ConfigurationChanged(HostConfiguration),
    AnimationSpeedChanged(AnimationSpeed),
    Requests,
    Streams(StreamTask<AospStreams<P>>),
    WatchesEnded,
    Clipboard(ClipboardMessage),
    Drag(OutputId, DragMessage),
    DragPipes(DragPipesMessage),
}

struct HostStart<P: NativeApi> {
    messages: mpsc::Receiver<HostMessage<P>>,
    configuration: HostConfiguration,
    animation_speed: AnimationSpeed,
}

pub struct HostLink<P: NativeApi> {
    start: HostStart<P>,
    channel: Arc<Channel<P>>,
}

struct AwaitingRunEnd<P: NativeApi> {
    messages: mpsc::Receiver<HostMessage<P>>,
    destroying: Vec<mpsc::SyncSender<()>>,
}

impl<P: NativeApi> HostLink<P> {
    #[must_use]
    pub fn capabilities() -> BTreeSet<Capability> {
        served_capabilities()
    }

    #[must_use]
    pub fn main_screen(&self) -> OutputId {
        self.channel.added.main()
    }

    pub fn start_clock(&self) -> Result<Arc<dyn Clock>, AospError> {
        self.channel.frames.start_clock()
    }

    #[must_use]
    pub fn display_frame_delivery(&self) -> Option<DisplayFrameDelivery<P>> {
        (self.channel.frames.follows_display())
            .then(|| DisplayFrameDelivery(self.channel.sender.clone()))
    }

    #[must_use]
    pub fn drawn_font_families(&self) -> Arc<dyn FontSource> {
        let drawn: Arc<DrawnFamilies> = Arc::clone(&self.channel.drawn_families);
        drawn
    }

    pub fn serve(
        self,
        links: AospLinks<P>,
        display_frames: Option<DisplayFrameRequests>,
    ) -> Result<(), AospError> {
        let Self { start, channel } = self;
        let HostStart {
            messages,
            configuration,
            animation_speed,
        } = start;
        let PlatformLinks { reports, requests } = links;
        let posted = channel.sender.clone();
        let presentation = channel.frames.presentation();
        let timing = WindowTiming {
            presentation,
            reports_presentation: channel.frames.follows_display(),
            display_frames,
        };
        let drawn_families = Arc::clone(&channel.drawn_families);
        let mut state = HostState::new(
            timing,
            channel.added.clone(),
            drawn_families,
            move |message| {
                if posted.send(message).is_err() {
                    log::debug!("the ended run did not read a message from its worker threads");
                }
            },
        );
        state.screens.admit_added(&reports);
        state.configure(configuration, &reports);
        report_animation_speed(animation_speed, &reports);
        let wake = channel.sender.clone();
        requests.on_arrival(move || {
            let _ended_platform_reads_nothing = wake.send(HostMessage::Requests);
        });
        let served = execute_messages(&messages, &requests, &reports, &mut state);
        let awaiting = AwaitingRunEnd {
            messages,
            destroying: state.screens.into_destroying(),
        };
        let kept =
            lock_unpoisoned(&channel.awaiting_run_end).map(|mut slot| *slot = Some(awaiting));
        served.and(kept.map_err(AospError::from))
    }
}

fn execute_messages<P: NativeApi>(
    messages: &mpsc::Receiver<HostMessage<P>>,
    requests: &lavashell_actor::Receiver<PlatformRequest>,
    reports: &AospReports<P>,
    state: &mut HostState<P>,
) -> Result<(), AospError> {
    for message in messages {
        if state.handle(message, requests, reports)?.is_break() {
            break;
        }
    }
    Ok(())
}

pub(crate) struct HostState<P: NativeApi> {
    pub(crate) screens: Screens<P>,
    watches: HostWatches,
    clipboard: HostClipboard,
    drags: HostDrags,
    touch_seats: TouchSeats,
    input_serials: InputSerials,
    scroll_factors: Option<ScrollFactors>,
    drawn_families: Arc<DrawnFamilies>,
}

impl<P: NativeApi> HostState<P> {
    pub(crate) fn new(
        timing: WindowTiming,
        added: AddedScreens,
        drawn_families: Arc<DrawnFamilies>,
        post: impl Fn(HostMessage<P>) + Send + Sync + 'static,
    ) -> Self {
        let post = Arc::new(post);
        let clipboard_post = Arc::clone(&post);
        let drag_post = Arc::clone(&post);
        Self {
            screens: Screens::new(timing, added),
            watches: HostWatches::new(move || post(HostMessage::WatchesEnded)),
            clipboard: HostClipboard::new(move |message| {
                clipboard_post(HostMessage::Clipboard(message));
            }),
            drags: HostDrags::new(move |message| drag_post(HostMessage::DragPipes(message))),
            touch_seats: TouchSeats::default(),
            input_serials: InputSerials::default(),
            scroll_factors: None,
            drawn_families,
        }
    }

    pub(crate) fn handle(
        &mut self,
        message: HostMessage<P>,
        requests: &lavashell_actor::Receiver<PlatformRequest>,
        reports: &AospReports<P>,
    ) -> Result<ControlFlow<()>, AospError> {
        match message {
            HostMessage::Requests => return self.execute_arrived(requests, reports),
            HostMessage::ScreensAdded => self.screens.admit_added(reports),
            HostMessage::ScreenRemoved(output) => {
                self.touch_seats.forget(output);
                self.drags.forget(output)?;
                self.screens.remove(output, reports)?;
            }
            HostMessage::Screen(output, message) => {
                self.screens.on_output(output)?.handle(message, reports)?;
            }
            HostMessage::Motion(output, event) => {
                let event = self.touch_seats.assign(output, event)?;
                let serial = (self.input_serials.issue()).map_err(AospError::NumberInputSerial)?;
                self.screens.on_output(output)?.report_motion(
                    event,
                    serial,
                    self.scroll_factors,
                    reports,
                );
            }
            HostMessage::Key(output, input) => {
                let screen = self.screens.on_output(output)?;
                screen.report_key(input, &mut self.input_serials, reports)?;
            }
            HostMessage::TimelineFrame { clock, at } => {
                clock.advance_to(at);
                self.screens.frame_main(reports);
            }
            HostMessage::DisplayFrame { requested, timing } => {
                self.screens.frame_requested(&requested, timing, reports);
            }
            HostMessage::Failed(error) => return Err(error),
            HostMessage::ConfigurationChanged(configuration) => {
                self.configure(configuration, reports);
            }
            HostMessage::AnimationSpeedChanged(animation_speed) => {
                report_animation_speed(animation_speed, reports);
            }
            HostMessage::Streams(task) => reports.run_on_streams(task),
            HostMessage::WatchesEnded => self.watches.join_ended_poller()?,
            HostMessage::Clipboard(message) => self.clipboard.handle(message, reports)?,
            HostMessage::Drag(output, message) => {
                let shown = self.screens.on_output(output)?.input_target();
                self.drags.handle(output, message, shown, reports)?;
            }
            HostMessage::DragPipes(message) => self.drags.handle_pipes(message, reports)?,
        }
        Ok(ControlFlow::Continue(()))
    }

    fn configure(&mut self, configuration: HostConfiguration, reports: &AospReports<P>) {
        let reported = apply_configuration(configuration, &self.drawn_families, reports);
        self.scroll_factors = ScrollFactors::updated(self.scroll_factors, reported);
    }

    fn execute_arrived(
        &mut self,
        requests: &lavashell_actor::Receiver<PlatformRequest>,
        reports: &AospReports<P>,
    ) -> Result<ControlFlow<()>, AospError> {
        loop {
            match requests.take_arrived() {
                Ok(arrived) if arrived.is_empty() => return Ok(ControlFlow::Continue(())),
                Ok(arrived) => {
                    self.screens.admit_added(reports);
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
        reports: &AospReports<P>,
    ) -> Result<(), AospError> {
        match request {
            PlatformRequest::Surface(request) => self.screens.execute(request, reports),
            PlatformRequest::Watch(request) => Ok(self.watches.execute(request, reports)?),
            PlatformRequest::Input(InputRequest::SetCursor(mouse, cursor)) => {
                self.screens.show_cursor(mouse, cursor);
                Ok(())
            }
            PlatformRequest::FrameDemand(surface, demand) => {
                self.screens.report_frame_demand(surface, demand)
            }
            PlatformRequest::Clipboard(request) => Ok(self.clipboard.execute(request, reports)?),
            PlatformRequest::TextInput(request) => {
                self.screens.change_text_session(request, reports)
            }
            PlatformRequest::DragSource(request) => {
                (self.drags).execute_source(request, &mut self.screens, reports)
            }
            PlatformRequest::DragTarget(request) => {
                Ok(self.drags.execute_target(request, reports)?)
            }
            PlatformRequest::Accessibility(request) => self.screens.change_accessibility(request),
            unsupported => Err(AospError::Unsupported(Box::new(unsupported))),
        }
    }
}

struct Served<P: NativeApi>(Arc<Channel<P>>);

impl<P: NativeApi> Drop for Served<P> {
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

struct Channel<P: NativeApi> {
    sender: mpsc::Sender<HostMessage<P>>,
    frames: FrameTimes,
    added: AddedScreens,
    unserved: Mutex<Option<HostStart<P>>>,
    awaiting_run_end: Mutex<Option<AwaitingRunEnd<P>>>,
    drawn_families: Arc<DrawnFamilies>,
}

pub struct AospHost<P: NativeApi>(Arc<Channel<P>>);

impl<P: NativeApi> Clone for AospHost<P> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the run that was started inside `AospHost::serve` has ended")]
pub struct RunEnded;

pub struct FrameTimeline<P: NativeApi> {
    clock: SteppedClock,
    sender: mpsc::Sender<HostMessage<P>>,
}

impl<P: NativeApi> FrameTimeline<P> {
    pub fn frame(&self, at: Duration) {
        let clock = self.clock.clone();
        let _ended_run_reads_nothing = self.sender.send(HostMessage::TimelineFrame { clock, at });
    }
}

impl<P: NativeApi> AospHost<P> {
    #[must_use]
    pub fn new(
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
    ) -> (Self, HostScreen<P>) {
        let (sender, messages) = mpsc::channel();
        Self::on_channel(
            sender,
            messages,
            display,
            configuration,
            animation_speed,
            FrameTimes::Display,
        )
    }

    pub fn with_frame_timeline(
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
        start: Duration,
    ) -> Result<(Self, HostScreen<P>, FrameTimeline<P>), AospHostError> {
        if start.is_zero() {
            return Err(AospHostError::TimelineStartsAtZero);
        }
        let (sender, messages) = mpsc::channel();
        let clock = SteppedClock::starting_at(start);
        let timeline = FrameTimeline {
            clock: clock.clone(),
            sender: sender.clone(),
        };
        let frames = FrameTimes::Timeline(clock);
        let (host, screen) = Self::on_channel(
            sender,
            messages,
            display,
            configuration,
            animation_speed,
            frames,
        );
        Ok((host, screen, timeline))
    }

    fn on_channel(
        sender: mpsc::Sender<HostMessage<P>>,
        messages: mpsc::Receiver<HostMessage<P>>,
        display: HostDisplay,
        configuration: HostConfiguration,
        animation_speed: AnimationSpeed,
        frames: FrameTimes,
    ) -> (Self, HostScreen<P>) {
        let added = AddedScreens::new(display);
        let main = added.main();
        let host = Self(Arc::new(Channel {
            sender,
            frames,
            added,
            unserved: Mutex::new(Some(HostStart {
                messages,
                configuration,
                animation_speed,
            })),
            awaiting_run_end: Mutex::new(None),
            drawn_families: Arc::default(),
        }));
        let screen = HostScreen::new(main, host.clone());
        (host, screen)
    }

    pub fn serve<T>(self, run: impl FnOnce(HostLink<P>) -> T) -> Result<T, AospHostError> {
        let start =
            (lock_unpoisoned(&self.0.unserved)?.take()).ok_or(AospHostError::HostAlreadyServed)?;
        let _awaiting_messages_end_on_drop = Served(Arc::clone(&self.0));
        Ok(run(HostLink {
            start,
            channel: self.0,
        }))
    }

    pub fn add_screen(&self, display: HostDisplay) -> Result<HostScreen<P>, AospHostError> {
        let output = (self.0.added.add(display)).map_err(AospHostError::NumberScreen)?;
        self.send(HostMessage::ScreensAdded);
        Ok(HostScreen::new(output, self.clone()))
    }

    pub fn configuration_changed(&self, configuration: HostConfiguration) {
        self.send(HostMessage::ConfigurationChanged(configuration));
    }

    pub fn animation_speed_changed(&self, animation_speed: AnimationSpeed) {
        self.send(HostMessage::AnimationSpeedChanged(animation_speed));
    }

    pub fn presentation_timing(&self) -> Result<PresentationTiming, RunEnded> {
        let presentation = self.0.frames.presentation();
        run_on_streams(self, move |streams, _painter| match presentation {
            Presentation::AtFrameTime if streams.supports_presentation_time() => {
                PresentationTiming::AtFrameTimes
            }
            Presentation::AtFrameTime | Presentation::AtOnce => PresentationTiming::AsSoonAsReady,
        })
    }

    fn send(&self, message: HostMessage<P>) {
        let _ended_run_reads_nothing = self.0.sender.send(message);
    }
}

pub fn run_on_streams<P: NativeApi, T: Send + 'static>(
    host: &AospHost<P>,
    task: impl FnOnce(&mut AospStreams<P>, &Painter) -> T + Send + 'static,
) -> Result<T, RunEnded> {
    let (reply, result) = mpsc::sync_channel(1);
    let task: StreamTask<AospStreams<P>> = Box::new(move |streams, painter| {
        let _caller_left = reply.send(task(streams, painter));
    });
    host.send(HostMessage::Streams(task));
    result.recv().map_err(|mpsc::RecvError| RunEnded)
}
