// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Clock, Closed, Merge, Receiver, Timeout, Waiter, Waker};
use rustix::event::{EventfdFlags, PollFd, PollFlags, eventfd, poll};
use rustix::io::{Errno, read, write};
use rustix::time::{
    Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec, timerfd_create,
    timerfd_settime,
};
use std::os::fd::OwnedFd;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

mod error;

pub use error::Error;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Received<T> {
    Items(Vec<T>),
    SendersGone,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Arrival<T> {
    Received(Received<T>),
    DeadlinePassed,
}

pub(crate) struct DeadlineReceiver<T: Merge> {
    items: Receiver<T>,
    waiter: Box<dyn Waiter>,
    arrived: Arc<ArrivalSignal>,
    deadline: OwnedFd,
}

struct ArrivalSignal {
    descriptor: OwnedFd,
    failure: OnceLock<Errno>,
}

impl<T: Merge + Send + 'static> DeadlineReceiver<T>
where
    T::Key: Send,
{
    pub(crate) fn new(items: Receiver<T>, clock: &dyn Clock) -> Result<Self, Error> {
        let flags = EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK;
        let descriptor = eventfd(0, flags).map_err(Error::CreateInputWake)?;
        let arrived = Arc::new(ArrivalSignal {
            descriptor,
            failure: OnceLock::new(),
        });
        let timer_flags = TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK;
        let deadline = timerfd_create(TimerfdClockId::Monotonic, timer_flags)
            .map_err(Error::CreateInputWake)?;
        let signalled = Arc::clone(&arrived);
        items.on_arrival(move || signalled.signal());
        let waker = items.waker();
        let waiter = clock.waiter(Arc::new(move || waker.wake()));
        Ok(Self {
            items,
            waiter,
            arrived,
            deadline,
        })
    }

    pub(crate) fn take_until(&self, deadline: Option<Duration>) -> Result<Arrival<T>, Error> {
        loop {
            self.check_signal()?;
            if let Some(received) = self.take_received() {
                return Ok(Arrival::Received(received));
            }
            let left = match self.waiter.wait_until(deadline) {
                Timeout::Passed => return Ok(Arrival::DeadlinePassed),
                Timeout::After(left) => Some(left),
                Timeout::Unbounded => None,
            };
            if let Some(received) = self.rest_and_wait(left)? {
                return Ok(Arrival::Received(received));
            }
        }
    }

    pub(crate) fn take_after_wake(&self) -> Result<Received<T>, Error> {
        self.check_signal()?;
        if let Some(received) = self.take_received() {
            return Ok(received);
        }
        if let Some(received) = self.rest_and_wait(None)? {
            return Ok(received);
        }
        self.check_signal()?;
        Ok(self.received())
    }

    pub(crate) fn waker(&self) -> Waker<T> {
        self.items.waker()
    }

    fn check_signal(&self) -> Result<(), Error> {
        match self.arrived.failure.get() {
            Some(&failure) => Err(Error::SignalInput(failure)),
            None => Ok(()),
        }
    }

    fn rest_and_wait(&self, left: Option<Duration>) -> Result<Option<Received<T>>, Error> {
        self.items.rest_if_empty();
        if let Some(received) = self.take_received() {
            return Ok(Some(received));
        }
        self.arm(left)?;
        let mut waits = [
            PollFd::new(&self.arrived.descriptor, PollFlags::IN),
            PollFd::new(&self.deadline, PollFlags::IN),
        ];
        match poll(&mut waits, None) {
            Ok(_) if waits[0].revents().contains(PollFlags::IN) => self.reset_signal()?,
            Ok(_) | Err(Errno::INTR) => {}
            Err(error) => return Err(Error::WaitForInput(error)),
        }
        Ok(None)
    }

    fn received(&self) -> Received<T> {
        match self.items.take_arrived() {
            Err(Closed) => Received::SendersGone,
            Ok(items) => Received::Items(items),
        }
    }

    fn take_received(&self) -> Option<Received<T>> {
        match self.received() {
            Received::Items(items) if items.is_empty() => None,
            received => Some(received),
        }
    }

    fn arm(&self, left: Option<Duration>) -> Result<(), Error> {
        let it_value = left.map_or(
            Ok(Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            }),
            Timespec::try_from,
        );
        let value = Itimerspec {
            it_interval: Timespec {
                tv_sec: 0,
                tv_nsec: 0,
            },
            it_value: it_value.map_err(Error::InputDeadline)?,
        };
        match timerfd_settime(&self.deadline, TimerfdTimerFlags::empty(), &value) {
            Ok(_) => Ok(()),
            Err(error) => Err(Error::WaitForInput(error)),
        }
    }

    fn reset_signal(&self) -> Result<(), Error> {
        let mut count = [0_u8; 8];
        match read(&self.arrived.descriptor, &mut count) {
            Ok(_) => Ok(()),
            Err(error) => Err(Error::WaitForInput(error)),
        }
    }
}

impl ArrivalSignal {
    fn signal(&self) {
        match write(&self.descriptor, &1_u64.to_ne_bytes()) {
            Ok(_) | Err(Errno::AGAIN) => {}
            Err(error) => {
                if let Err(later) = self.failure.set(error) {
                    log::debug!("the input signal failed again after it first failed: {later}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
