// SPDX-License-Identifier: GPL-3.0-only

mod actors;
mod error;
mod events;
mod facts;
mod frames;
mod hosted;
mod input;
mod layers;
mod open_surfaces;
mod outputs;
mod pacing;
mod panels;
mod reports;
mod surfaces;
mod text_input;
mod transfers;

pub use error::{Stopped, ViewError};
pub(crate) use frames::ComposedFrame;

use crate::controls_actor::ControlsOutput;
use crate::deadline_receiver::{Arrival, DeadlineReceiver};
use crate::input::InputRouter;
use crate::layers::Layers;
use crate::observers::Observers;
use crate::platform_facts::FactsInbox;
use crate::renderer_actor::{RendererOutput, RendererStopped};
use crate::run::{RunError, RuntimeSetup, SurfaceSetup};
use crate::run_end::RunEnd;
use crate::scene_pipeline::BuilderReport;
use crate::scheduler::{Redraw, RedrawPolicy, SchedulerInput, SchedulerOutput};
use crate::session_lock::LockConfiguration;
use crate::text_sessions::PublishedTextSessions;
use crate::view_actions::ActionQueue;
use crate::view_messages::ViewMessages;
use crate::window_requests::{WindowRequestRoute, route_window_request};
use actors::{ActorSetup, ActorStops, Actors, AttachedSurfaces};
use lavashell_actor::{Clock, Closed, Merge, MergeEffect, Outlet, Sender};
use lavashell_core::platform::PlatformFacts;
use lavashell_platform::{
    Backend, CacheDirectory, Capability, HostFacts, PlatformEvent, PlatformRequest,
    RenderedPlatform, Reports, SessionLockRequest,
};
use lavashell_renderer::SystemFonts;
use lavashell_renderer::text::Shaper;
use open_surfaces::OpenSurfaces;
use outputs::Outputs;
use pacing::FramePacing;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;
use transfers::Transfers;

pub(crate) enum ViewInput {
    Platform(PlatformEvent),
    Scheduler(SchedulerOutput),
    Renderer(RendererOutput),
    Controls(ControlsOutput),
    Builder(BuilderReport),
    Messages,
    Facts,
    Stopped(Stopped),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum ViewKey {
    Platform(<PlatformEvent as Merge>::Key),
    SceneWake,
    SchedulerWake,
    Messages,
    Facts,
}

impl Merge for ViewInput {
    type Key = ViewKey;

    fn effect(&self) -> MergeEffect<ViewKey> {
        match self {
            Self::Platform(event) => event.effect().map(ViewKey::Platform),
            Self::Scheduler(SchedulerOutput::WakeAt(_)) => {
                MergeEffect::Overwrites(ViewKey::SchedulerWake)
            }
            Self::Renderer(RendererOutput::SceneWake(_)) => {
                MergeEffect::Overwrites(ViewKey::SceneWake)
            }
            Self::Messages => MergeEffect::Overwrites(ViewKey::Messages),
            Self::Facts => MergeEffect::Overwrites(ViewKey::Facts),
            Self::Scheduler(_)
            | Self::Renderer(_)
            | Self::Controls(_)
            | Self::Builder(_)
            | Self::Stopped(_) => MergeEffect::Appends,
        }
    }

    fn absorb(&mut self, later: Self) {
        match (self, later) {
            (Self::Platform(event), Self::Platform(later)) => event.absorb(later),
            (earlier, later) => *earlier = later,
        }
    }
}

pub(crate) struct StopNotice {
    inbox: Sender<ViewInput>,
    stopped: Stopped,
}

impl StopNotice {
    pub(crate) fn new(inbox: &Sender<ViewInput>, stopped: Stopped) -> Self {
        Self {
            inbox: inbox.clone(),
            stopped,
        }
    }
}

impl Drop for StopNotice {
    fn drop(&mut self) {
        let _views_gone = self.inbox.push(ViewInput::Stopped(self.stopped));
    }
}

struct ActorOutlet<T> {
    outlet: Outlet<T>,
    _notice: StopNotice,
}

fn observer<T: 'static>(
    inbox: &Sender<ViewInput>,
    wrap: fn(T) -> ViewInput,
    stopped: Stopped,
) -> Box<dyn FnMut(T) -> Result<(), Closed> + Send> {
    let link = ActorOutlet {
        outlet: inbox.outlet(wrap),
        _notice: StopNotice::new(inbox, stopped),
    };
    Box::new(move |output| link.push(output))
}

impl<T> ActorOutlet<T> {
    fn push(&self, output: T) -> Result<(), Closed> {
        self.outlet.push(output)
    }
}

pub(crate) struct ViewActor<P: RenderedPlatform> {
    platform: PlatformFacts,
    surfaces: OpenSurfaces,
    layers: Layers,
    outputs: Outputs,
    actors: Actors<P>,
    shaper: Shaper,
    requests: Sender<PlatformRequest>,
    input: InputRouter,
    accessibility: bool,
    text_sessions: Option<PublishedTextSessions>,
    transfers: Transfers,
    action_queue: ActionQueue,
    messages: ViewMessages,
    facts: FactsInbox,
    observers: Observers,
    run_end: RunEnd,
    pacing: FramePacing,
    clock: Arc<dyn Clock>,
}

pub(crate) struct Connected<P: RenderedPlatform> {
    pub(crate) backend: Option<P::Backend>,
    pub(crate) host: HostFacts,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) cache_directory: Option<CacheDirectory>,
}

impl<P: RenderedPlatform> ViewActor<P> {
    pub(crate) fn start(
        mut setup: RuntimeSetup,
        system_fonts: SystemFonts,
        offered: &BTreeSet<Capability>,
        connected: Connected<P>,
        requests: Sender<PlatformRequest>,
        inbox: &Sender<ViewInput>,
    ) -> Result<Self, RunError<P>> {
        let Connected {
            backend,
            host,
            clock,
            cache_directory,
        } = connected;
        setup.provide_sent_platform();
        let redraw = choose_redraw(&setup, (backend.as_ref()).is_some_and(Backend::shows_scene));
        let RuntimeSetup {
            platform,
            surfaces,
            layers_per_output,
            session_lock,
            renderer: renderer_choices,
            run_end,
            preference_overrides,
            input_filter,
            observers,
            watches,
            clipboard,
            action_queue,
            messages,
            facts,
            drags,
            hosted,
        } = setup;
        let renderer_setup = (renderer_choices.into_setup(system_fonts, cache_directory))
            .map_err(RunError::RegisterFonts)?;
        let fonts = renderer_setup.fonts.clone();
        let actor_setup = ActorSetup {
            backend,
            renderer: renderer_setup,
            redraw,
        };
        let actors = Actors::start(actor_setup, &clock, inbox)?;
        messages.wake_on_arrival(&inbox.outlet(|()| ViewInput::Messages));
        facts.wake_on_arrival(inbox.outlet(|()| ViewInput::Facts));
        let shaper = Shaper::new(&fonts).map_err(RunError::CreateShaper)?;
        let mut actor = Self {
            platform,
            surfaces: OpenSurfaces::new(&preference_overrides, offered, hosted),
            layers: Layers::new(layers_per_output),
            outputs: Outputs::new(host),
            actors,
            shaper,
            requests,
            input: InputRouter::new(input_filter),
            accessibility: offered.contains(&Capability::Accessibility),
            text_sessions: (offered.contains(&Capability::InputMethods))
                .then(PublishedTextSessions::default),
            transfers: Transfers::new(clipboard, drags, watches, &action_queue, offered),
            action_queue,
            messages,
            facts,
            observers,
            run_end,
            pacing: FramePacing::default(),
            clock,
        };
        actor.open_setup_surfaces(surfaces, session_lock)?;
        Ok(actor)
    }

    pub(crate) fn reports(
        &self,
        inbox: &Sender<ViewInput>,
    ) -> Result<Reports<P::Control, P::Backend>, RendererStopped> {
        self.actors.reports(inbox, Arc::clone(&self.clock))
    }

    pub(crate) fn run(&mut self, inputs: &DeadlineReceiver<ViewInput>) -> Result<(), ViewError> {
        loop {
            self.turn()?;
            if self.finished() {
                return Ok(());
            }
            for request in self.transfers.watches.take_requests() {
                self.request(PlatformRequest::Watch(request))?;
            }
            match inputs.take_until(self.take_deadline())? {
                Arrival::Items(items) => self.handle_batch(items)?,
                Arrival::DeadlinePassed => {}
                Arrival::SendersGone => return Err(ViewError::Stopped(Stopped::Platform)),
            }
        }
    }

    pub(crate) fn stop(
        mut self,
        inputs: &DeadlineReceiver<ViewInput>,
        ran: Result<(), ViewError>,
    ) -> (Result<(), ViewError>, ActorStops<P>) {
        let (renderer, controls, attached) = match &mut self.actors.attached {
            AttachedSurfaces::Rendered(renderer) => (renderer.stop(), Ok(()), Stopped::Renderer),
            AttachedSurfaces::Unrendered(controls) => (Ok(()), controls.stop(), Stopped::Controls),
        };
        let ran = ran.and_then(|()| self.handle_until(inputs, attached));
        let scheduler = self.actors.scheduler.stop();
        let ran = ran.and_then(|()| self.handle_until(inputs, Stopped::Scheduler));
        let scene = self.actors.scene.stop();
        self.action_queue.close();
        self.transfers.close(self.surfaces.records_mut());
        let stops = ActorStops {
            renderer,
            controls,
            scheduler,
            scene,
        };
        (ran, stops)
    }

    fn handle_until(
        &mut self,
        inputs: &DeadlineReceiver<ViewInput>,
        part: Stopped,
    ) -> Result<(), ViewError> {
        loop {
            let Arrival::Items(items) = inputs.take_until(None)? else {
                return Err(ViewError::Stopped(part));
            };
            let (stops_of_part, items): (Vec<_>, Vec<_>) = (items.into_iter())
                .partition(|input| matches!(input, ViewInput::Stopped(ended) if *ended == part));
            self.handle_batch(items)?;
            if !stops_of_part.is_empty() {
                return Ok(());
            }
        }
    }

    fn open_setup_surfaces(
        &mut self,
        surfaces: Vec<SurfaceSetup>,
        session_lock: Option<LockConfiguration>,
    ) -> Result<(), ViewError> {
        for surface in surfaces {
            match surface {
                SurfaceSetup::Window(window, view) => {
                    self.update_layers()?;
                    self.open_window(window, *view)?;
                }
                SurfaceSetup::Panel(layer) => self.layers.add(layer),
            }
        }
        self.update_layers()?;
        if let Some(configuration) = session_lock {
            self.start_lock(configuration)?;
        }
        Ok(())
    }

    fn turn(&mut self) -> Result<(), ViewError> {
        self.update_layers()?;
        self.update_panels()?;
        self.update_lock()?;
        self.render()?;
        self.publish_text_sessions()?;
        for request in self.surfaces.focus_grab_requests() {
            self.request(PlatformRequest::FocusGrab(request))?;
        }
        self.carry_out_window_requests()
    }

    fn carry_out_window_requests(&mut self) -> Result<(), ViewError> {
        for (surface, request) in self.surfaces.records().take_window_requests() {
            match route_window_request(surface, request, self.input.last_press(surface)) {
                Some(WindowRequestRoute::Platform(control)) => {
                    self.request(PlatformRequest::WindowControl(control))?;
                }
                Some(WindowRequestRoute::CloseSurface) => {
                    if let Some(destroy) = self.surfaces.close(surface) {
                        self.execute_surface_request(destroy)?;
                    }
                }
                None => {}
            }
        }
        Ok(())
    }

    fn handle_batch(&mut self, inputs: Vec<ViewInput>) -> Result<(), ViewError> {
        for input in inputs {
            self.handle(input)?;
            self.surfaces.records_mut().deliver_to_guests();
            self.surfaces.records_mut().provide_reported_locals();
        }
        Ok(())
    }

    fn handle(&mut self, input: ViewInput) -> Result<(), ViewError> {
        match input {
            ViewInput::Platform(event) => self.platform_event(event),
            ViewInput::Scheduler(output) => self.scheduler_output(output),
            ViewInput::Renderer(output) => self.renderer_output(output),
            ViewInput::Controls(output) => self.controls_output(output),
            ViewInput::Builder(report) => {
                self.scene_report(report);
                Ok(())
            }
            ViewInput::Messages => {
                self.messages.deliver();
                Ok(())
            }
            ViewInput::Facts => {
                self.provide_sent_platform();
                Ok(())
            }
            ViewInput::Stopped(stopped) => Err(stopped.into()),
        }
    }

    fn request(&self, request: PlatformRequest) -> Result<(), ViewError> {
        send_request(&self.requests, request)
    }

    fn schedule(&self, input: SchedulerInput) {
        let _gone_scheduler_ends_the_run = self.actors.scheduler.send(input);
    }

    fn take_deadline(&mut self) -> Option<Duration> {
        let now = self.clock.now();
        let exit = (self.run_end.exit_in(now)).and_then(|wait| now.checked_add(wait));
        exit.into_iter().chain(self.pacing.take_deadline(now)).min()
    }

    fn finished(&mut self) -> bool {
        let anything_open = self.layers.keeps_run_going()
            || self.outputs.keeps_run_going()
            || self.surfaces.records().any_open();
        (self.run_end).finished(self.clock.now(), anything_open)
    }

    fn start_lock(&mut self, configuration: LockConfiguration) -> Result<(), ViewError> {
        let outputs = self.outputs.start_lock(configuration)?;
        self.request(PlatformRequest::Lock(SessionLockRequest::Lock))?;
        for output in outputs {
            self.open_lock_surface(output)?;
        }
        Ok(())
    }
}

fn choose_redraw(setup: &RuntimeSetup, shows_scene: bool) -> RedrawPolicy {
    let observers = &setup.observers;
    let scene = if shows_scene {
        Redraw::Continuous
    } else {
        Redraw::OnChange
    };
    let display_timed = if observers.tick.is_some() || observers.frame.is_some() {
        Redraw::Continuous
    } else {
        scene
    };
    RedrawPolicy {
        display_timed,
        app_timed: scene,
    }
}

fn send_request(
    requests: &Sender<PlatformRequest>,
    request: PlatformRequest,
) -> Result<(), ViewError> {
    requests
        .push(request)
        .map_err(|Closed| ViewError::Stopped(Stopped::Platform))
}

#[cfg(test)]
mod tests;
