// SPDX-License-Identifier: GPL-3.0-only
use lavashell_ids::IdsExhausted;
use std::io;

#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    #[error("cannot make the socket to the guest non-blocking")]
    NonBlocking(#[source] io::Error),
    #[error("cannot duplicate the socket to the guest")]
    Duplicate(#[source] io::Error),
    #[error("cannot create the event that wakes the thread serving the guest")]
    Wake(#[source] io::Error),
    #[error("cannot start the thread that serves the guest")]
    Spawn(#[source] io::Error),
    #[error("every namespace number is used, so the guest cannot be grafted")]
    Namespace(#[source] IdsExhausted),
}
