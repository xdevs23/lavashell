// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::geometry::{NonNegativeInsets, NonNegativeSize, Viewport};
use lavashell_core::units::NumberError;
use lavashell_hosting_protocol::GuestViewport;

pub(super) fn guest_viewport(viewport: Viewport) -> Result<GuestViewport, NumberError> {
    Ok(GuestViewport {
        size: NonNegativeSize::try_new(viewport.size)?,
        density: viewport.density,
        insets: NonNegativeInsets::default(),
    })
}
