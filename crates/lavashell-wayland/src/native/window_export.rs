// SPDX-License-Identifier: GPL-3.0-only
use crate::sctk;
use lavashell_core::surface::SurfaceId;
use lavashell_core::window::ExportedWindowIdentifier;
use sctk::dispatch2::Dispatch2;
use sctk::reexports::client::protocol::wl_surface::WlSurface;
use sctk::reexports::client::{Connection, Dispatch, QueueHandle};
use sctk::reexports::protocols::xdg::foreign::zv2::client::{
    zxdg_exported_v2::{self, ZxdgExportedV2},
    zxdg_exporter_v2::ZxdgExporterV2,
};

pub(crate) trait WindowExportHandler: Sized {
    fn window_exported(&mut self, surface: SurfaceId, identifier: ExportedWindowIdentifier);
}

pub(crate) struct ExportedSurface(SurfaceId);

pub(crate) struct WindowExport(ZxdgExportedV2);

impl WindowExport {
    pub(crate) fn create<D>(
        exporter: &ZxdgExporterV2,
        wl: &WlSurface,
        qh: &QueueHandle<D>,
        surface: SurfaceId,
    ) -> Self
    where
        D: Dispatch<ZxdgExportedV2, ExportedSurface> + 'static,
    {
        Self(exporter.export_toplevel(wl, qh, ExportedSurface(surface)))
    }
}

impl Drop for WindowExport {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

impl<D: WindowExportHandler> Dispatch2<ZxdgExportedV2, D> for ExportedSurface {
    fn event(
        &self,
        state: &mut D,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let zxdg_exported_v2::Event::Handle { handle } = event else {
            return;
        };
        let Self(surface) = *self;
        match ExportedWindowIdentifier::wayland(&handle) {
            Ok(identifier) => state.window_exported(surface, identifier),
            Err(refusal) => log::warn!(
                "the compositor exported surface {} without a usable handle: {refusal}",
                surface.get()
            ),
        }
    }
}

#[cfg(test)]
mod wire_tests;
