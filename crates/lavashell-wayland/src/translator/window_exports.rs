// SPDX-License-Identifier: GPL-3.0-only
use super::Translator;
use crate::native::WindowExportHandler;
use lavashell_core::surface::SurfaceId;
use lavashell_core::window::ExportedWindowIdentifier;
use lavashell_platform::SurfaceEvent;

impl WindowExportHandler for Translator {
    fn window_exported(&mut self, surface: SurfaceId, identifier: ExportedWindowIdentifier) {
        if self.surfaces.is_live(surface) {
            self.links
                .report((surface, SurfaceEvent::WindowExported(identifier)));
        }
    }
}

#[cfg(test)]
mod tests;
