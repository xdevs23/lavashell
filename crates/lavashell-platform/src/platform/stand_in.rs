// SPDX-License-Identifier: GPL-3.0-only
use super::{Connection, HostFacts, Platform, PlatformLinks, Reports};
use crate::{Backend, SurfaceControl};
use lavashell_actor::{Outlet, SystemClock, mailbox};
use std::sync::Arc;

impl<P: Platform> Connection<P> {
    #[must_use]
    pub fn without_outputs(platform: P) -> Self {
        Self {
            platform,
            backend: None,
            host: HostFacts {
                outputs: Vec::new(),
                reports_presentation: false,
            },
            clock: Arc::new(SystemClock::start()),
        }
    }
}

impl<C: SurfaceControl, B: Backend> PlatformLinks<C, B> {
    #[must_use]
    pub fn discarding_reports() -> Self {
        let (_requests, requests) = mailbox();
        Self {
            reports: Reports {
                view: Outlet::new(|_| Ok(())),
                scheduler: Outlet::new(|_| Ok(())),
                renderer: Outlet::new(|_| Ok(())),
                streams: Outlet::new(|_| Ok(())),
                clock: Arc::new(SystemClock::start()),
            },
            requests,
        }
    }
}
