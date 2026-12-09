// SPDX-License-Identifier: GPL-3.0-only
use lavashell::errors::NextStep;
use lavashell::prelude::FontRegistrationError;
use lavashell_example_support::{ExampleError, ExampleStep};
use lavashell_hosting::{ConnectError, GuestError};
use std::io;
use std::process::ExitStatus;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Example(#[from] lavashell_example_support::Error),
    #[error(transparent)]
    Setup(#[from] lavashell::SetupError),
    #[error("cannot create the socket between the host and the guest process")]
    CreateSocket(#[source] io::Error),
    #[error("cannot find the executable to start the guest process from")]
    FindExecutable(#[source] io::Error),
    #[error("cannot start the guest process")]
    SpawnGuest(#[source] io::Error),
    #[error("cannot wait for the guest process to end")]
    WaitForGuest(#[source] io::Error),
    #[error("the guest process ended with {0}")]
    GuestFailed(ExitStatus),
    #[error("cannot host the view that the guest process serves")]
    Connect(#[source] ConnectError),
    #[error("cannot take the socket to the host from standard input")]
    TakeSocket(#[source] io::Error),
    #[error("cannot register the fonts for the guest view")]
    RegisterFonts(#[source] FontRegistrationError),
    #[error("cannot load the fonts for the guest view")]
    LoadFonts(#[source] lavashell_renderer::Error),
    #[error("the guest view stopped serving the host")]
    Serve(#[source] GuestError),
}

impl ExampleError for Error {
    type Step = ExampleStep;

    fn next_step(&self) -> ExampleStep {
        match self {
            Self::Example(error) => error.next_step(),
            Self::Setup(_)
            | Self::CreateSocket(_)
            | Self::FindExecutable(_)
            | Self::SpawnGuest(_)
            | Self::WaitForGuest(_)
            | Self::GuestFailed(_)
            | Self::Connect(_)
            | Self::TakeSocket(_)
            | Self::RegisterFonts(_)
            | Self::LoadFonts(_)
            | Self::Serve(_) => NextStep::ReportTheFailure.into(),
        }
    }
}
