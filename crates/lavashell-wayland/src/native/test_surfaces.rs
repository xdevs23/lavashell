// SPDX-License-Identifier: GPL-3.0-only
use super::{NativeRole, OwnedWlSurface, Surface, SurfaceExtensions};
use std::sync::Arc;

pub(crate) fn surface_without_accessibility(
    window: Arc<OwnedWlSurface>,
    extensions: SurfaceExtensions,
    role: NativeRole,
) -> Surface {
    Surface {
        accessibility: None,
        extensions,
        role,
        window,
    }
}
