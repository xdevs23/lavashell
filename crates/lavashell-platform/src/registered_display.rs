// SPDX-License-Identifier: GPL-3.0-only
use crate::registered_backend::erase_controls_in;
use crate::{
    AnyControl, Capability, Connection, FrameWorkHints, Platform, PlatformLinks, RegisteredBackend,
};
use lavashell_error_chain::InOrder;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum RegisteredDisplayError {
    #[error("the store does not contain a display")]
    NoDisplayRegistered,
    #[error("every registered display fails to connect: {}", InOrder(.0))]
    Connect(Vec<ErasedFailure>),
    #[error(transparent)]
    Serve(ErasedFailure),
}

impl NamesNextStep for RegisteredDisplayError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NoDisplayRegistered => NextStep::ReportTheFailure,
            Self::Connect(failures) => {
                (failures.last()).map_or(NextStep::ReportTheFailure, NamesNextStep::next_step)
            }
            Self::Serve(failure) => failure.next_step(),
        }
    }
}

type ConnectDisplay = fn(Arc<Store>) -> Result<Connection<RegisteredDisplay>, ErasedFailure>;

#[derive(Default)]
struct DisplayLayer {
    displays: Vec<ConnectDisplay>,
}

pub trait RegistrableDisplay:
    Platform<Setup = Arc<Store>, Backend = RegisteredBackend, Error: NamesNextStep + Sync>
{
}

impl<P> RegistrableDisplay for P where
    P: Platform<Setup = Arc<Store>, Backend = RegisteredBackend, Error: NamesNextStep + Sync>
{
}

pub fn add_display<P: RegistrableDisplay>(store: &mut Store) {
    store.layer(|layer: &mut DisplayLayer| {
        layer.displays.push(|registered| {
            Ok(P::connect(registered)
                .map_err(ErasedFailure::of)?
                .map_platform(|display| RegisteredDisplay {
                    display: Box::new(display),
                }))
        });
    });
}

pub struct RegisteredDisplay {
    display: Box<dyn ErasedDisplay>,
}

trait ErasedDisplay: Send {
    fn capabilities(&self) -> BTreeSet<Capability>;

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>>;

    fn serve(
        self: Box<Self>,
        links: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), ErasedFailure>;
}

impl<P: RegistrableDisplay> ErasedDisplay for P {
    fn capabilities(&self) -> BTreeSet<Capability> {
        Platform::capabilities(self)
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        Platform::frame_work_hints(self)
    }

    fn serve(
        self: Box<Self>,
        PlatformLinks { reports, requests }: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), ErasedFailure> {
        let links = PlatformLinks {
            reports: erase_controls_in(reports),
            requests,
        };
        Platform::serve(*self, links).map_err(ErasedFailure::of)
    }
}

impl Platform for RegisteredDisplay {
    type Setup = Store;
    type Error = RegisteredDisplayError;
    type Backend = RegisteredBackend;
    type Control = AnyControl;

    fn connect(registered: Store) -> Result<Connection<Self>, RegisteredDisplayError> {
        let registered = Arc::new(registered);
        let layer = (registered.get::<DisplayLayer>())
            .ok_or(RegisteredDisplayError::NoDisplayRegistered)?;
        let mut failures = Vec::new();
        for connect in &layer.displays {
            match connect(Arc::clone(&registered)) {
                Ok(connection) => return Ok(connection),
                Err(failure) => failures.push(failure),
            }
        }
        Err(RegisteredDisplayError::Connect(failures))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.display.capabilities()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        self.display.frame_work_hints()
    }

    fn serve(
        self,
        links: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), RegisteredDisplayError> {
        (self.display.serve(links)).map_err(RegisteredDisplayError::Serve)
    }
}

#[cfg(test)]
mod tests;
