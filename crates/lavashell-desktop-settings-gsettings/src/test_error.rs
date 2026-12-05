// SPDX-License-Identifier: GPL-3.0-only
use calloop::InsertError;
use calloop::futures::ExecutorDestroyed;
use lavashell_actor::Closed;
use lavashell_desktop::ServicesStartError;
use lavashell_desktop_portal::PortalError;
use lavashell_event_loop::EventLoopFailure;
use lavashell_test_fixtures::FrameFailure;
use lavashell_test_fixtures::test_bus::TestBusError;

#[derive(Debug, thiserror::Error)]
pub(crate) enum TestError {
    #[error("the bus failed")]
    Bus(#[from] zbus::Error),
    #[error("the event loop failed")]
    EventLoop(#[source] EventLoopFailure),
    #[error("the portal client failed")]
    Portal(#[from] PortalError),
    #[error(transparent)]
    TestBus(#[from] TestBusError),
    #[error(transparent)]
    Frame(#[from] FrameFailure),
    #[error("the watch on the desktop settings could not be started")]
    ScheduleWatch(#[source] ExecutorDestroyed),
    #[error("the watch on the portal stopped sending updates before the test ended")]
    UpdatesClosed,
    #[error("the watch on the portal ended before the test did")]
    WatchEnded,
    #[error("the source reported a local the test does not read")]
    OtherLocal,
    #[error("the desktop services could not start")]
    Start(#[from] ServicesStartError),
    #[error("the view stopped receiving events")]
    View(#[from] Closed),
    #[error("the view received an event that is not the report of a local")]
    NotALocalReport,
}

impl<T> From<InsertError<T>> for TestError {
    fn from(failure: InsertError<T>) -> Self {
        Self::EventLoop(failure.into())
    }
}

impl From<calloop::Error> for TestError {
    fn from(error: calloop::Error) -> Self {
        Self::EventLoop(error.into())
    }
}
