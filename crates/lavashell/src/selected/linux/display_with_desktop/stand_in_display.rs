// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{Capability, Connection, Platform, PlatformLinks};
use lavashell_renderer_vulkan::HeadlessBackend;
use lavashell_store::Store;
use lavashell_test_platform_stand_ins::{NoControl, connection_without_outputs};
use std::collections::BTreeSet;

#[derive(Debug, thiserror::Error)]
#[error("the stand-in display fails")]
pub struct DisplayFailed;

impl NamesNextStep for DisplayFailed {
    fn next_step(&self) -> NextStep {
        NextStep::UseSupportingPlatform
    }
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
        Ok(connection_without_outputs(Self { served: Ok(()) }))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        BTreeSet::new()
    }

    fn frame_work_hints(&self) -> Option<std::sync::Arc<dyn lavashell_platform::FrameWorkHints>> {
        None
    }

    fn serve(self, _links: PlatformLinks<NoControl, HeadlessBackend>) -> Result<(), DisplayFailed> {
        self.served
    }
}
