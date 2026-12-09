// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use lavashell_actor::{Clock, Timeout, Waiter};
use lavashell_web_host::DomTimestamp;
use send_wrapper::SendWrapper;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use web_sys::{Performance, Window};

#[derive(Clone)]
pub(crate) struct BrowserClock(SendWrapper<Rc<PageTime>>);

struct PageTime {
    performance: Performance,
    latest: Cell<Duration>,
}

impl BrowserClock {
    pub(crate) fn of(window: &Window) -> Result<Self, WebPlatformError> {
        let performance = window
            .performance()
            .ok_or(WebPlatformError::NoPerformance)?;
        Ok(Self(SendWrapper::new(Rc::new(PageTime {
            performance,
            latest: Cell::new(Duration::ZERO),
        }))))
    }
}

impl PageTime {
    fn now(&self) -> Duration {
        let latest = self.latest.get();
        let read = DomTimestamp(self.performance.now()).duration();
        let now = read.map_or(latest, |read| read.max(latest));
        self.latest.set(now);
        now
    }
}

impl Clock for BrowserClock {
    fn now(&self) -> Duration {
        self.0.now()
    }

    fn waiter(&self, wake: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Waiter> {
        drop(wake);
        Box::new(self.clone())
    }
}

impl Waiter for BrowserClock {
    fn wait_until(&self, deadline: Option<Duration>) -> Timeout {
        Timeout::until(deadline, self.0.now())
    }
}
