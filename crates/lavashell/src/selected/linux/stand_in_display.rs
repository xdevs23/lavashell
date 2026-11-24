// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::{Outlet, SystemClock, mailbox};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{
    Capability, Connection, HostFacts, Platform, PlatformLinks, Reports, SurfaceControl,
};
use lavashell_renderer_vulkan::HeadlessBackend;
use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
#[error("the stand-in display fails")]
pub struct DisplayFailed;

impl NamesNextStep for DisplayFailed {
    fn next_step(&self) -> NextStep {
        NextStep::UseSupportingPlatform
    }
}

pub struct NoControl;

impl SurfaceControl for NoControl {
    type Error = Infallible;
    type Message = ();

    fn receive(&mut self, (): ()) {}
}

pub struct StandInDisplay<Setup> {
    pub setup: Setup,
    pub served: Result<(), DisplayFailed>,
}

impl<Setup: Send + 'static> Platform for StandInDisplay<Setup> {
    type Setup = Setup;
    type Error = DisplayFailed;
    type Backend = HeadlessBackend;
    type Control = NoControl;

    fn connect(setup: Setup) -> Result<Connection<Self>, DisplayFailed> {
        Ok(Connection {
            platform: Self {
                setup,
                served: Ok(()),
            },
            backend: None,
            host: HostFacts {
                outputs: Vec::new(),
                reports_presentation: false,
            },
            clock: Arc::new(SystemClock::start()),
        })
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(self, _links: PlatformLinks<NoControl, HeadlessBackend>) -> Result<(), DisplayFailed> {
        self.served
    }
}

pub fn links() -> PlatformLinks<NoControl, HeadlessBackend> {
    let (_requests, requests) = mailbox();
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
