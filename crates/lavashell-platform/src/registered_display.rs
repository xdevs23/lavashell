// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    AnyControl, Capability, Connection, NativeDisplay, Platform, PlatformLinks, RegisteredBackend,
    Reports, SurfaceAttachment, SurfaceControl,
};
use lavashell_actor::Outlet;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::{SharedRendererImplementation, first_registered_renderer};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::error::Error;
use std::fmt;

trait DisplayCause: Error + NamesNextStep + Send + Sync + 'static {}

impl<E: Error + NamesNextStep + Send + Sync + 'static> DisplayCause for E {}

#[derive(Debug)]
pub struct DisplayFailure {
    cause: Box<dyn DisplayCause>,
}

impl DisplayFailure {
    fn of(cause: impl DisplayCause) -> Self {
        Self {
            cause: Box::new(cause),
        }
    }
}

impl fmt::Display for DisplayFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.cause, formatter)
    }
}

impl Error for DisplayFailure {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause.source()
    }
}

impl NamesNextStep for DisplayFailure {
    fn next_step(&self) -> NextStep {
        self.cause.next_step()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RegisteredDisplayError {
    #[error("the store does not contain a display")]
    NoDisplayRegistered,
    #[error("the store does not contain a renderer for native displays")]
    NoRendererRegistered,
    #[error(transparent)]
    Connect(DisplayFailure),
    #[error(transparent)]
    Serve(DisplayFailure),
}

impl NamesNextStep for RegisteredDisplayError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NoDisplayRegistered | Self::NoRendererRegistered => NextStep::ReportTheFailure,
            Self::Connect(failure) | Self::Serve(failure) => failure.next_step(),
        }
    }
}

type ConnectDisplay = fn(
    SharedRendererImplementation<NativeDisplay>,
) -> Result<Connection<RegisteredDisplay>, DisplayFailure>;

#[derive(Default)]
struct DisplayLayer {
    displays: Vec<ConnectDisplay>,
}

pub fn add_display<P>(store: &mut Store)
where
    P: Platform<
            Setup = SharedRendererImplementation<NativeDisplay>,
            Backend = RegisteredBackend,
            Error: NamesNextStep + Sync,
        >,
{
    store.layer(|layer: &mut DisplayLayer| layer.displays.push(connect_erased::<P>));
}

fn connect_erased<P>(
    renderer: SharedRendererImplementation<NativeDisplay>,
) -> Result<Connection<RegisteredDisplay>, DisplayFailure>
where
    P: Platform<
            Setup = SharedRendererImplementation<NativeDisplay>,
            Backend = RegisteredBackend,
            Error: NamesNextStep + Sync,
        >,
{
    Ok(P::connect(renderer)
        .map_err(DisplayFailure::of)?
        .map_platform(|display| RegisteredDisplay {
            display: Box::new(display),
        }))
}

pub struct RegisteredDisplay {
    display: Box<dyn ErasedDisplay>,
}

trait ErasedDisplay: Send {
    fn capabilities(&self) -> BTreeSet<Capability>;

    fn serve(
        self: Box<Self>,
        links: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), DisplayFailure>;
}

impl<P: Platform<Backend = RegisteredBackend, Error: NamesNextStep + Sync>> ErasedDisplay for P {
    fn capabilities(&self) -> BTreeSet<Capability> {
        Platform::capabilities(self)
    }

    fn serve(
        self: Box<Self>,
        PlatformLinks { reports, requests }: PlatformLinks<AnyControl, RegisteredBackend>,
    ) -> Result<(), DisplayFailure> {
        let links = PlatformLinks {
            reports: erase_controls_in(reports),
            requests,
        };
        Platform::serve(*self, links).map_err(DisplayFailure::of)
    }
}

fn erase_controls_in<C: SurfaceControl>(
    Reports {
        view,
        scheduler,
        renderer,
        streams,
        clock,
    }: Reports<AnyControl, RegisteredBackend>,
) -> Reports<C, RegisteredBackend> {
    Reports {
        view,
        scheduler,
        renderer: Outlet::new(move |attachment| renderer.push(erase_control(attachment))),
        streams,
        clock,
    }
}

fn erase_control<C: SurfaceControl, W>(
    attachment: SurfaceAttachment<C, W>,
) -> SurfaceAttachment<AnyControl, W> {
    match attachment {
        SurfaceAttachment::Attach(attach) => {
            SurfaceAttachment::Attach(Box::new(attach.map_control(AnyControl::new)))
        }
        SurfaceAttachment::Control { surface, message } => SurfaceAttachment::Control {
            surface,
            message: Box::new(message),
        },
        SurfaceAttachment::Detach(surface) => SurfaceAttachment::Detach(surface),
    }
}

impl Platform for RegisteredDisplay {
    type Setup = Store;
    type Error = RegisteredDisplayError;
    type Backend = RegisteredBackend;
    type Control = AnyControl;

    fn connect(registered: Store) -> Result<Connection<Self>, RegisteredDisplayError> {
        let connect = (registered.get::<DisplayLayer>())
            .and_then(|layer| layer.displays.first().copied())
            .ok_or(RegisteredDisplayError::NoDisplayRegistered)?;
        let renderer = first_registered_renderer::<NativeDisplay>(&registered)
            .ok_or(RegisteredDisplayError::NoRendererRegistered)?;
        connect(renderer).map_err(RegisteredDisplayError::Connect)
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
