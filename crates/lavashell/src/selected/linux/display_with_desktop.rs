// SPDX-License-Identifier: GPL-3.0-only
use lavashell_desktop::{DesktopServices, ServicesStartError};
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_platform::{Capability, Connection, FrameWorkHints, Platform, PlatformLinks};
use lavashell_store::Store;
use std::collections::BTreeSet;
use std::sync::Arc;

pub struct DisplayWithDesktop<D> {
    display: D,
    services: DesktopServices,
}

#[derive(Debug, thiserror::Error)]
pub enum DisplayWithDesktopError<E> {
    #[error(transparent)]
    Display(E),
    #[error("the desktop services cannot start")]
    StartServices(#[source] ServicesStartError),
}

impl<E: NamesNextStep> NamesNextStep for DisplayWithDesktopError<E> {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Display(error) => error.next_step(),
            Self::StartServices(error) => error.next_step(),
        }
    }
}

impl<D: Platform<Setup = Store>> Platform for DisplayWithDesktop<D> {
    type Setup = Store;
    type Error = DisplayWithDesktopError<D::Error>;
    type Backend = D::Backend;
    type Control = D::Control;

    fn connect(registered: Store) -> Result<Connection<Self>, Self::Error> {
        let services = DesktopServices::set_up(&registered);
        Ok(D::connect(registered)
            .map_err(DisplayWithDesktopError::Display)?
            .map_platform(|display| Self { display, services }))
    }

    fn capabilities(&self) -> BTreeSet<Capability> {
        self.display.capabilities()
    }

    fn frame_work_hints(&self) -> Option<Arc<dyn FrameWorkHints>> {
        self.display.frame_work_hints()
    }

    fn serve(self, links: PlatformLinks<D::Control, D::Backend>) -> Result<(), Self::Error> {
        let view = links.reports.view.clone();
        (self.services)
            .watch_while(view, || self.display.serve(links))
            .map_err(DisplayWithDesktopError::StartServices)?
            .map_err(DisplayWithDesktopError::Display)
    }
}

#[cfg(test)]
mod stand_in_display;
#[cfg(test)]
mod tests;
