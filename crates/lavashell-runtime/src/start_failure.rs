// SPDX-License-Identifier: GPL-3.0-only
use crate::run::RunError;
use crate::stoppable_actor::StartedActors;
use crate::view_actor::ViewError;
use lavashell_platform::RenderedPlatform;

pub(crate) struct StartFailure<P: RenderedPlatform> {
    pub(crate) error: RunError<P>,
    pub(crate) started: StartedActors,
}

impl<P: RenderedPlatform> StartFailure<P> {
    pub(crate) fn after_starting(error: impl Into<RunError<P>>, started: StartedActors) -> Self {
        Self {
            error: error.into(),
            started,
        }
    }

    #[cfg(unix)]
    pub(crate) fn stop_started_actors(self) -> RunError<P> {
        self.started.wait_for_ends();
        self.error
    }
}

impl<P: RenderedPlatform> From<RunError<P>> for StartFailure<P> {
    fn from(error: RunError<P>) -> Self {
        Self::after_starting(error, StartedActors::default())
    }
}

impl<P: RenderedPlatform> From<ViewError> for StartFailure<P> {
    fn from(error: ViewError) -> Self {
        Self::from(RunError::View(error))
    }
}
