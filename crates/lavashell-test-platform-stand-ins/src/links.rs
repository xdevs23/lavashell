// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Outlet, SystemClock, mailbox};
use lavashell_platform::{
    Backend, Connection, HostFacts, Platform, PlatformLinks, Reports, SurfaceControl,
};
use std::sync::Arc;

#[must_use]
pub fn connection_without_outputs<P: Platform>(platform: P) -> Connection<P> {
    Connection {
        platform,
        backend: None,
        host: HostFacts {
            outputs: Vec::new(),
            reports_presentation: false,
        },
        clock: Arc::new(SystemClock::start()),
        cache_directory: None,
    }
}

#[must_use]
pub fn links_discarding_reports<C: SurfaceControl, B: Backend>() -> PlatformLinks<C, B> {
    let (request_sender, requests) = mailbox();
    drop(request_sender);
    PlatformLinks {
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
