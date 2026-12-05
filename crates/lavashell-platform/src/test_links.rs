// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    Backend, Connection, HostFacts, Platform, PlatformLinks, Reports, SurfaceAttachment,
    SurfaceControl,
};
use lavashell_actor::{Closed, Outlet, SystemClock, mailbox};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, SendError};

pub(crate) fn connection_without_outputs<P: Platform>(platform: P) -> Connection<P> {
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

type ForwardedAttachments<C, B> = Receiver<SurfaceAttachment<C, <B as Backend>::Surface>>;

pub(crate) fn links_forwarding_attachments<C: SurfaceControl, B: Backend>()
-> (PlatformLinks<C, B>, ForwardedAttachments<C, B>) {
    let (forwarded, attachments) = mpsc::channel();
    let (request_sender, requests) = mailbox();
    drop(request_sender);
    let links = PlatformLinks {
        reports: Reports {
            view: Outlet::new(|_| Ok(())),
            scheduler: Outlet::new(|_| Ok(())),
            renderer: Outlet::new(move |attachment| {
                (forwarded.send(attachment)).map_err(|SendError(_unreceived)| Closed)
            }),
            streams: Outlet::new(|_| Ok(())),
            clock: Arc::new(SystemClock::start()),
        },
        requests,
    };
    (links, attachments)
}
