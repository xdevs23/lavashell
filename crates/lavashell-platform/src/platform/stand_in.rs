// SPDX-License-Identifier: GPL-3.0-only
use super::{Connection, HostFacts, Platform, PlatformLinks, Reports};
use crate::{Backend, SurfaceAttachment, SurfaceControl};
use lavashell_actor::{Closed, Outlet, SystemClock, mailbox};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError};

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
            cache_directory: None,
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

    #[must_use]
    pub fn forwarding_attachments() -> (Self, Receiver<SurfaceAttachment<C, B::Surface>>) {
        let (forwarded, attachments) = mpsc::channel();
        let mut links = Self::discarding_reports();
        links.reports.renderer = Outlet::new(move |attachment| {
            (forwarded.send(attachment)).map_err(|SendError(_unreceived)| Closed)
        });
        (links, attachments)
    }
}
