// SPDX-License-Identifier: GPL-3.0-only
mod error;
mod scene_revisions;
mod session;

pub use error::GuestError;

use lavashell_core::view::{TextMeasurer, View};
use session::GuestSession;
use std::os::unix::net::UnixStream;

pub fn serve_hosted_view(
    socket: UnixStream,
    view: View,
    measurer: impl TextMeasurer,
) -> Result<(), GuestError> {
    GuestSession::connect(socket, view, measurer)?.serve()
}
