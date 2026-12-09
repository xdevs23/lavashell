// SPDX-License-Identifier: GPL-3.0-only
use super::{Next, StopInputs, Stopped, Stopping, ViewActor, ViewEnd, ViewError, ViewInput};
use crate::deadline_receiver::{Arrival, DeadlineReceiver, Received};
use lavashell_platform::RenderedPlatform;
use std::sync::Arc;

impl<P: RenderedPlatform> ViewActor<P> {
    pub(crate) fn run(&mut self, inputs: &DeadlineReceiver<ViewInput>) -> Result<(), ViewError> {
        loop {
            let Next::WaitUntil(deadline) = self.step()? else {
                return Ok(());
            };
            match inputs.take_until(deadline)? {
                Arrival::Received(Received::Items(items)) => self.handle_batch(items)?,
                Arrival::DeadlinePassed => {}
                Arrival::Received(Received::SendersGone) => {
                    return Err(ViewError::Stopped(Stopped::Platform));
                }
            }
        }
    }

    pub(crate) fn stop(
        self,
        inputs: &DeadlineReceiver<ViewInput>,
        ran: Result<(), ViewError>,
    ) -> ViewEnd<P> {
        let waker = Arc::new(inputs.waker());
        let mut stopping = Box::new(self).begin_stop(ran, move || waker.wake());
        loop {
            stopping = match stopping {
                Stopping::Ended(end) => return end,
                Stopping::Waiting(stop) => stop.receive(match inputs.take_after_wake() {
                    Ok(Received::Items(items)) => StopInputs::Arrived(items),
                    Ok(Received::SendersGone) => StopInputs::SendersGone,
                    Err(error) => StopInputs::Failed(error.into()),
                }),
            };
        }
    }
}
