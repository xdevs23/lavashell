// SPDX-License-Identifier: GPL-3.0-only

use crate::app::App;
use crate::clipboard::ClipboardTransfers;
use crate::controls_actor::PlatformControlsError;
use crate::deadline_receiver::DeadlineReceiver;
use crate::drag::Drags;
use crate::input::InputFilter;
use crate::layer_surface::LayerSurface;
use crate::layers::{Layer, LayersPerOutput};
use crate::observers::Observers;
use crate::platform_facts::FactsInbox;
use crate::renderer_actor::PlatformRendererError;
use crate::renderer_choices::RendererChoices;
use crate::run_end::RunEnd;
use crate::session_lock::LockConfiguration;
use crate::view_actions::ActionQueue;
use crate::view_actor::{Connected, StopNotice, Stopped, ViewActor, ViewError};
use crate::view_messages::ViewMessages;
use crate::watches::Watches;
use crate::window::Window;
use crate::{logging, registry, scene_pipeline};
use lavashell_actor::{JoinError, SpawnError, mailbox, mailbox_on};
use lavashell_core::platform::PlatformFacts;
use lavashell_core::preferences::PreferenceOverrides;
use lavashell_core::view::View;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{Capability, PlatformLinks, RenderedPlatform};
use lavashell_renderer::SystemFonts;
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;
use std::{convert, io, thread};

pub(crate) enum SurfaceSetup {
    Window(Window, Box<View>),
    Panel(Layer),
}

pub(crate) struct RuntimeSetup {
    pub platform: PlatformFacts,
    pub surfaces: Vec<SurfaceSetup>,
    pub layers_per_output: Option<LayersPerOutput>,
    pub session_lock: Option<LockConfiguration>,
    pub renderer: RendererChoices,
    pub run_end: RunEnd,
    pub preference_overrides: PreferenceOverrides,
    pub input_filter: Option<InputFilter>,
    pub observers: Observers,
    pub watches: Watches,
    pub clipboard: ClipboardTransfers,
    pub action_queue: ActionQueue,
    pub messages: ViewMessages,
    pub facts: FactsInbox,
    pub drags: Drags,
}

impl RuntimeSetup {
    pub fn panels(&self) -> impl Iterator<Item = &LayerSurface> {
        self.surfaces.iter().filter_map(|surface| match surface {
            SurfaceSetup::Panel(layer) => Some(layer.surface()),
            SurfaceSetup::Window(..) => None,
        })
    }

    pub fn provide_platform(&mut self, platform: PlatformFacts) {
        for surface in &self.surfaces {
            if let SurfaceSetup::Window(_, view) = surface {
                view.provide_platform(platform.clone());
            }
        }
        self.platform = platform;
    }

    pub fn provide_sent_platform(&mut self) {
        if let Some(platform) = self.facts.take_latest() {
            self.provide_platform(platform);
        }
    }

    pub fn has_surfaces(&self) -> bool {
        !self.surfaces.is_empty() || self.layers_per_output.is_some() || self.session_lock.is_some()
    }
}

#[derive(thiserror::Error)]
pub enum RunError<P: RenderedPlatform> {
    #[error("the app has not added a window, a layer or a session lock")]
    NoSurfaces,
    #[error("the platform does not support what the app uses: {}", registry::Listed(.0))]
    Unsupported(BTreeSet<Capability>),
    #[error(transparent)]
    Platform(P::Error),
    #[error("the thread of the platform could not be started")]
    SpawnPlatform(#[source] io::Error),
    #[error("the thread of the platform panicked")]
    PlatformPanicked,
    #[error("the renderer could not start")]
    StartRenderer(#[source] SpawnError<PlatformRendererError<P>>),
    #[error("the renderer failed")]
    RunRenderer(#[source] JoinError<PlatformRendererError<P>>),
    #[error("the surface controls kept without a renderer could not start")]
    StartControls(#[source] SpawnError<PlatformControlsError<P>>),
    #[error("the surface controls kept without a renderer failed")]
    RunControls(#[source] JoinError<PlatformControlsError<P>>),
    #[error("the painter that sets up how text is shaped without a renderer could not be created")]
    CreatePainter(#[source] lavashell_renderer::Error),
    #[error("the fonts of the app could not be registered")]
    RegisterFonts(#[source] lavashell_renderer::FontRegistrationError),
    #[error("the shaper that measures text for the views could not be created")]
    CreateShaper(#[source] lavashell_renderer::Error),
    #[error("the choreographer or the scene builder failed")]
    SceneFailed(#[source] Arc<scene_pipeline::Error>),
    #[error(transparent)]
    View(#[from] ViewError),
}

impl<P: RenderedPlatform> fmt::Debug for RunError<P> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, field): (&str, Option<&dyn fmt::Debug>) = match self {
            Self::NoSurfaces => ("NoSurfaces", None),
            Self::Unsupported(missing) => ("Unsupported", Some(missing)),
            Self::Platform(error) => ("Platform", Some(error)),
            Self::SpawnPlatform(error) => ("SpawnPlatform", Some(error)),
            Self::PlatformPanicked => ("PlatformPanicked", None),
            Self::StartRenderer(error) => ("StartRenderer", Some(error)),
            Self::RunRenderer(error) => ("RunRenderer", Some(error)),
            Self::StartControls(error) => ("StartControls", Some(error)),
            Self::RunControls(error) => ("RunControls", Some(error)),
            Self::CreatePainter(error) => ("CreatePainter", Some(error)),
            Self::RegisterFonts(error) => ("RegisterFonts", Some(error)),
            Self::CreateShaper(error) => ("CreateShaper", Some(error)),
            Self::SceneFailed(error) => ("SceneFailed", Some(error)),
            Self::View(error) => ("View", Some(error)),
        };
        (field.into_iter())
            .fold(&mut formatter.debug_tuple(name), |tuple, field| {
                tuple.field(field)
            })
            .finish()
    }
}

impl<P: RenderedPlatform> NamesNextStep for RunError<P>
where
    P::Error: NamesNextStep,
    PlatformRendererError<P>: NamesNextStep,
    PlatformControlsError<P>: NamesNextStep,
{
    fn next_step(&self) -> NextStep {
        match self {
            Self::Unsupported(_) => NextStep::UseSupportingPlatform,
            Self::Platform(error) => error.next_step(),
            Self::SpawnPlatform(_)
            | Self::StartRenderer(SpawnError::Thread(_))
            | Self::StartControls(SpawnError::Thread(_)) => NextStep::FreeSystemResources,
            Self::StartRenderer(SpawnError::Start(error))
            | Self::RunRenderer(JoinError::Failed(error)) => error.next_step(),
            Self::StartControls(SpawnError::Start(error))
            | Self::RunControls(JoinError::Failed(error)) => error.next_step(),
            Self::CreatePainter(error) | Self::CreateShaper(error) => error.next_step(),
            Self::RegisterFonts(error) => error.next_step(),
            Self::SceneFailed(error) => error.next_step(),
            Self::View(error) => error.next_step(),
            Self::NoSurfaces
            | Self::PlatformPanicked
            | Self::StartRenderer(SpawnError::Panicked)
            | Self::RunRenderer(JoinError::Panicked)
            | Self::StartControls(SpawnError::Panicked)
            | Self::RunControls(JoinError::Panicked) => NextStep::ReportTheFailure,
        }
    }
}

pub fn run<P: RenderedPlatform>(
    app: App,
    registered: Store,
    platform_setup: impl FnOnce(Store) -> P::Setup,
) -> Result<(), RunError<P>> {
    run_with_backend::<P>(app, registered, platform_setup, convert::identity)
}

pub fn run_with_backend<P: RenderedPlatform>(
    app: App,
    mut registered: Store,
    platform_setup: impl FnOnce(Store) -> P::Setup,
    configure_backend: impl FnOnce(P::Backend) -> P::Backend,
) -> Result<(), RunError<P>> {
    logging::install_default_logger();
    app.register_shaders(&mut registered);
    let setup = app.into_setup();
    if !setup.has_surfaces() {
        return Err(RunError::NoSurfaces);
    }
    let system_fonts = SystemFonts::registered_in(&registered);
    drive::<P>(
        setup,
        system_fonts,
        platform_setup(registered),
        configure_backend,
    )
}

pub(crate) fn drive<P: RenderedPlatform>(
    setup: RuntimeSetup,
    system_fonts: SystemFonts,
    platform_setup: P::Setup,
    configure_backend: impl FnOnce(P::Backend) -> P::Backend,
) -> Result<(), RunError<P>> {
    let connection = P::connect(platform_setup).map_err(RunError::Platform)?;
    let clock = connection.clock;
    let offered = connection.platform.capabilities();
    let missing = registry::missing(&setup, &offered);
    if !missing.is_empty() {
        return Err(RunError::Unsupported(missing));
    }
    let (inbox, inputs) = mailbox_on(clock.as_ref());
    let inputs =
        DeadlineReceiver::new(inputs, clock.as_ref()).map_err(ViewError::DeadlineReceiver)?;
    let (requests, platform_requests) = mailbox();
    let connected = Connected {
        backend: connection.backend.map(configure_backend),
        host: connection.host,
        clock: Arc::clone(&clock),
        cache_directory: connection.cache_directory,
    };
    let mut view =
        ViewActor::<P>::start(setup, system_fonts, &offered, connected, requests, &inbox)?;
    let reports = view.reports(&inbox).map_err(ViewError::from)?;
    let links = PlatformLinks {
        reports,
        requests: platform_requests,
    };
    let notice = StopNotice::new(&inbox, Stopped::Platform);
    let platform = connection.platform;
    let served = thread::Builder::new()
        .name("platform".to_owned())
        .spawn(move || {
            let _notice_on_end = notice;
            platform.serve(links)
        })
        .map_err(RunError::SpawnPlatform)?;
    drop(inbox);
    let ran = view.run(&inputs);
    let (ran, stops) = view.stop(&inputs, ran);
    drop(inputs);
    let renderer = stops.renderer.map_err(RunError::RunRenderer);
    let controls = stops.controls.map_err(RunError::RunControls);
    let scheduler = stops
        .scheduler
        .map_err(|error| RunError::View(ViewError::SchedulerActor(error)));
    let scene = stops.scene.map_err(RunError::SceneFailed);
    let platform = match served.join() {
        Ok(served) => served.map_err(RunError::Platform),
        Err(_panic) => Err(RunError::PlatformPanicked),
    };
    let Err(error) = ran else {
        return renderer
            .and(controls)
            .and(scheduler)
            .and(scene)
            .and(platform);
    };
    let stopped = match error {
        ViewError::Stopped(Stopped::Renderer) => renderer,
        ViewError::Stopped(Stopped::Controls) => controls,
        ViewError::Stopped(Stopped::Scene) => scene,
        ViewError::Stopped(Stopped::Scheduler) => scheduler,
        ViewError::Stopped(Stopped::Platform) => platform,
        _ => Ok(()),
    };
    stopped.and(Err(RunError::View(error)))
}

#[cfg(test)]
mod tests;
