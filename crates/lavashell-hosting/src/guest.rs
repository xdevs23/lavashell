// SPDX-License-Identifier: GPL-3.0-only
mod accessibility_revisions;
mod error;
mod scene_revisions;
mod session;

pub use error::GuestError;

use crate::RefreshConfig;
use lavashell_core::reactive::State;
use lavashell_core::view::{TextMeasurer, View};
use session::GuestSession;
use std::os::unix::net::UnixStream;

pub fn serve_hosted_view(
    socket: UnixStream,
    view: View,
    measurer: impl TextMeasurer,
) -> Result<(), GuestError> {
    serve_hosted_view_paced(socket, view, measurer, State::new(RefreshConfig::Variable))
}

pub fn serve_hosted_view_paced(
    socket: UnixStream,
    view: View,
    measurer: impl TextMeasurer,
    refresh: State<RefreshConfig>,
) -> Result<(), GuestError> {
    GuestSession::connect(socket, view, measurer, refresh)?.serve()
}
