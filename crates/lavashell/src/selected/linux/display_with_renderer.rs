// SPDX-License-Identifier: GPL-3.0-only
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{Capability, Connection, NativeDisplay, Platform, PlatformLinks};
use lavashell_renderer::{SharedRendererImplementation, first_registered_renderer};
use lavashell_store::Store;
use std::collections::BTreeSet;

pub struct DisplayWithRenderer<D> {
    display: D,
}

#[derive(Debug, thiserror::Error)]
pub enum DisplayWithRendererError<E> {
    #[error("the store does not contain a renderer for native displays")]
    NoRendererRegistered,
    #[error(transparent)]
    Display(E),
}

impl<E: NamesNextStep> NamesNextStep for DisplayWithRendererError<E> {
    fn next_step(&self) -> NextStep {
        match self {
            Self::NoRendererRegistered => NextStep::ReportTheFailure,
            Self::Display(error) => error.next_step(),
        }
    }
}

impl<D: Platform<Setup = SharedRendererImplementation<NativeDisplay>>> Platform
    for DisplayWithRenderer<D>
{
    type Setup = Store;
    type Error = DisplayWithRendererError<D::Error>;
    type Backend = D::Backend;
    type Control = D::Control;

    fn connect(registered: Store) -> Result<Connection<Self>, Self::Error> {
        let renderer = first_registered_renderer::<NativeDisplay>(&registered)
            .ok_or(DisplayWithRendererError::NoRendererRegistered)?;
        Ok(D::connect(renderer)
            .map_err(DisplayWithRendererError::Display)?
            .map_platform(|display| Self { display }))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.display.capabilities()
    }

    fn serve(self, links: PlatformLinks<D::Control, D::Backend>) -> Result<(), Self::Error> {
        self.display
            .serve(links)
            .map_err(DisplayWithRendererError::Display)
    }
}

#[cfg(test)]
#[path = "display_with_renderer/tests.rs"]
mod tests;
