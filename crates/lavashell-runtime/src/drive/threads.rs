// SPDX-License-Identifier: GPL-3.0-only
use super::{StartedViews, connect_views, run_outcome};
use crate::deadline_receiver::DeadlineReceiver;
use crate::run::{RunError, RuntimeSetup};
use crate::start_failure::StartFailure;
use crate::view_actor::{StopNotice, Stopped, ViewError};
use lavashell_actor::ActorHome;
use lavashell_platform::RenderedPlatform;
use lavashell_renderer::SystemFonts;
use std::thread;

pub(crate) fn drive<P: RenderedPlatform>(
    setup: RuntimeSetup,
    system_fonts: SystemFonts,
    platform_setup: P::Setup,
    configure_backend: impl FnOnce(P::Backend) -> P::Backend,
) -> Result<(), RunError<P>> {
    let (views, inputs) = connect_views::<P>(setup, platform_setup, configure_backend)?;
    let inputs = DeadlineReceiver::new(inputs, views.clock().as_ref())
        .map_err(ViewError::DeadlineReceiver)?;
    let StartedViews {
        platform,
        mut view,
        inbox,
        links,
    } = (views.start(system_fonts, &ActorHome::Threads))
        .map_err(StartFailure::stop_started_actors)?;
    let notice = StopNotice::new(&inbox, Stopped::Platform);
    let served = thread::Builder::new()
        .name("platform".to_owned())
        .spawn(move || {
            let served = platform.serve(links);
            drop(notice);
            served
        });
    let served = match served {
        Ok(served) => served,
        Err(error) => {
            drop(inbox);
            let end = view.stop(&inputs, Err(ViewError::Stopped(Stopped::Platform)));
            return run_outcome(end, Err(RunError::SpawnPlatform(error)));
        }
    };
    drop(inbox);
    let ran = view.run(&inputs);
    let end = view.stop(&inputs, ran);
    drop(inputs);
    let platform = match served.join() {
        Ok(served) => served.map_err(RunError::Platform),
        Err(_) => Err(RunError::PlatformPanicked),
    };
    run_outcome(end, platform)
}
