// SPDX-License-Identifier: GPL-3.0-only
use crate::{Platform, PlatformLinks};
use lavashell_actor::TimedEventLoop;
use std::rc::Rc;

pub type ServedOnEventLoop<E> = Box<dyn FnOnce(Result<(), E>)>;

pub trait EventLoopPlatform: Platform {
    fn serve_on(
        self,
        event_loop: Rc<dyn TimedEventLoop>,
        links: PlatformLinks<Self::Control, Self::Backend>,
        served: ServedOnEventLoop<Self::Error>,
    );
}
