// SPDX-License-Identifier: GPL-3.0-only
use crate::registered_backend::erase_controls_in;
use crate::{
    AnyControl, Capability, Connection, NativeDisplay, Platform, PlatformLinks, RegisteredBackend,
};
use lavashell_error_chain::InOrder;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::{SharedRendererImplementation, first_registered_renderer};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum RegisteredDisplayError {
    #[error("the store does not contain a display")]
    NoDisplayRegistered,
    #[error("the store does not contain a renderer for native displays")]
    NoRendererRegistered,
    #[error("every registered display fails to connect: {}", InOrder(.0))]
    Connect(Vec<ErasedFailure>),
    #[error(transparent)]
    Serve(ErasedFailure),
}

impl NamesNextStep for RegisteredDisplayError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NoDisplayRegistered | Self::NoRendererRegistered => NextStep::ReportTheFailure,
            Self::Connect(failures) => {
                (failures.last()).map_or(NextStep::ReportTheFailure, NamesNextStep::next_step)
            }
            Self::Serve(failure) => failure.next_step(),
        }
    }
}

type ConnectDisplay = fn(
    SharedRendererImplementation<NativeDisplay>,
) -> Result<Connection<RegisteredDisplay>, ErasedFailure>;

#[derive(Default)]
struct DisplayLayer {
    displays: Vec<ConnectDisplay>,
}

pub trait RegistrableDisplay:
    Platform<
        Setup = SharedRendererImplementation<NativeDisplay>,
        Backend = RegisteredBackend,
        Error: NamesNextStep + Sync,
    >
{
}

impl<P> RegistrableDisplay for P where
    P: Platform<
            Setup = SharedRendererImplementation<NativeDisplay>,
            Backend = RegisteredBackend,
            Error: NamesNextStep + Sync,
        >
{
}

pub fn add_display<P: RegistrableDisplay>(store: &mut Store) {
    store.layer(|layer: &mut DisplayLayer| {
        layer.displays.push(|renderer| {
            Ok(P::connect(renderer)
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

    fn serve(
        self: Box<Self>,
        links: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), ErasedFailure>;
}

impl<P: RegistrableDisplay> ErasedDisplay for P {
    fn capabilities(&self) -> BTreeSet<Capability> {
        Platform::capabilities(self)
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
        let layer = (registered.get::<DisplayLayer>())
            .ok_or(RegisteredDisplayError::NoDisplayRegistered)?;
        let renderer = first_registered_renderer::<NativeDisplay>(&registered)
            .ok_or(RegisteredDisplayError::NoRendererRegistered)?;
        let mut failures = Vec::new();
        for connect in &layer.displays {
            match connect(Arc::clone(&renderer)) {
                Ok(connection) => return Ok(connection),
                Err(failure) => failures.push(failure),
            }
        }
        Err(RegisteredDisplayError::Connect(failures))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.display.capabilities()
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
