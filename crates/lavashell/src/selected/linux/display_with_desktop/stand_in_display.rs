// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{Capability, Connection, Platform, PlatformLinks, SurfaceControl};
use lavashell_renderer_vulkan::HeadlessBackend;
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::convert::Infallible;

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

pub struct StandInDisplay {
    pub served: Result<(), DisplayFailed>,
}

impl Platform for StandInDisplay {
    type Setup = Store;
    type Error = DisplayFailed;
    type Backend = HeadlessBackend;
    type Control = NoControl;

    fn connect(_: Store) -> Result<Connection<Self>, DisplayFailed> {
        Ok(Connection::without_outputs(Self { served: Ok(()) }))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn serve(self, _links: PlatformLinks<NoControl, HeadlessBackend>) -> Result<(), DisplayFailed> {
        self.served
    }
}
