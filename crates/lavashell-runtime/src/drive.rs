// SPDX-License-Identifier: GPL-3.0-only
pub(crate) mod event_loop;
#[cfg(unix)]
pub(crate) mod threads;

use crate::registry;
use crate::run::{RunError, RuntimeSetup};
use crate::start_failure::StartFailure;
use crate::view_actor::{Connected, Stopped, ViewActor, ViewEnd, ViewError, ViewInput, ViewLinks};
use lavashell_actor::{ActorHome, Clock, Receiver, Sender, mailbox, mailbox_on};
use lavashell_platform::{Capability, PlatformLinks, RenderedPlatform};
use lavashell_renderer::SystemFonts;
use std::collections::BTreeSet;
use std::sync::Arc;

struct ConnectedViews<P: RenderedPlatform> {
    setup: RuntimeSetup,
    platform: P,
    connected: Connected<P>,
    offered: BTreeSet<Capability>,
    inbox: Sender<ViewInput>,
}

struct StartedViews<P: RenderedPlatform> {
    platform: P,
    view: ViewActor<P>,
    inbox: Sender<ViewInput>,
    links: PlatformLinks<P::Control, P::Backend>,
}

fn connect_views<P: RenderedPlatform>(
    setup: RuntimeSetup,
    platform_setup: P::Setup,
    configure_backend: impl FnOnce(P::Backend) -> P::Backend,
) -> Result<(ConnectedViews<P>, Receiver<ViewInput>), RunError<P>> {
    let connection = P::connect(platform_setup).map_err(RunError::Platform)?;
    let offered = connection.platform.capabilities();
    let frame_work_hints = connection.platform.frame_work_hints();
    let missing = registry::missing(&setup, &offered);
    if !missing.is_empty() {
        return Err(RunError::Unsupported(missing));
    }
    let (inbox, inputs) = mailbox_on(connection.clock.as_ref());
    let views = ConnectedViews {
        setup,
        platform: connection.platform,
        connected: Connected {
            backend: connection.backend.map(configure_backend),
            host: connection.host,
            clock: connection.clock,
            cache_directory: connection.cache_directory,
            frame_work_hints,
        },
        offered,
        inbox,
    };
    Ok((views, inputs))
}

impl<P: RenderedPlatform> ConnectedViews<P> {
    fn clock(&self) -> Arc<dyn Clock> {
        Arc::clone(&self.connected.clock)
    }

    fn start(
        self,
        system_fonts: SystemFonts,
        home: &ActorHome,
    ) -> Result<StartedViews<P>, StartFailure<P>> {
        let Self {
            setup,
            platform,
            connected,
            offered,
            inbox,
        } = self;
        let (requests, platform_requests) = mailbox();
        let links = ViewLinks {
            requests,
            inbox: &inbox,
            home,
        };
        let view = ViewActor::<P>::start(setup, system_fonts, &offered, connected, links)?;
        let reports = match view.reports(&inbox) {
            Ok(reports) => reports,
            Err(stopped) => {
                let error = ViewError::from(stopped);
                return Err(StartFailure::after_starting(error, view.into_started()));
            }
        };
        Ok(StartedViews {
            platform,
            view,
            inbox,
            links: PlatformLinks {
                reports,
                requests: platform_requests,
            },
        })
    }
}

fn run_outcome<P: RenderedPlatform>(
    end: ViewEnd<P>,
    platform: Result<(), RunError<P>>,
) -> Result<(), RunError<P>> {
    let ViewEnd { ran, stops } = end;
    let renderer = failure_of(stops.renderer).map_err(RunError::RunRenderer);
    let controls = failure_of(stops.controls).map_err(RunError::RunControls);
    let scheduler = failure_of(stops.scheduler)
        .map_err(|error| RunError::View(ViewError::SchedulerActor(error)));
    let scene = failure_of(stops.scene).map_err(RunError::SceneFailed);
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

fn failure_of<E>(stop: Option<Result<(), E>>) -> Result<(), E> {
    match stop {
        Some(Err(failure)) => Err(failure),
        Some(Ok(())) | None => Ok(()),
    }
}
