// SPDX-License-Identifier: GPL-3.0-only
use super::Translator;
use crate::native::{TextInputHandler, TextInputs};
use crate::sctk;
use lavashell_core::input_method::TextCommand;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::SurfaceEvent;
use sctk::reexports::client::protocol::wl_surface::WlSurface;

impl TextInputHandler for Translator {
    fn text_inputs(&mut self) -> &mut TextInputs {
        &mut self.text_inputs
    }

    fn surface_of(&self, wl: &WlSurface) -> Option<SurfaceId> {
        self.find_surface(wl)
    }

    fn report_text(&mut self, surface: SurfaceId, command: TextCommand) {
        self.links.report((surface, SurfaceEvent::Text(command)));
    }
}
