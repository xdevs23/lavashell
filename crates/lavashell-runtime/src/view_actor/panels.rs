// SPDX-License-Identifier: GPL-3.0-only
use super::ViewActor;
use super::frames::send_surface_state;
use crate::panels::{RequestedExtents, Transaction};
use crate::scene_pipeline::FrameStatus;
use crate::scheduler::SchedulerInput;
use crate::view_actor::ViewError;
use lavashell_core::geometry::Size;
use lavashell_core::panel::PanelGeometry;
use lavashell_core::units::Dp;
use lavashell_platform::{PanelRequest, PlatformRequest, RenderedPlatform};

pub(super) const OPENING_LENGTH: Dp = Dp::new(1.0);

impl<P: RenderedPlatform> ViewActor<P> {
    pub(super) fn update_panels(&mut self) -> Result<(), ViewError> {
        let mut changed_states = Vec::new();
        for (id, update) in self.surfaces.panel_updates(self.clock.now()) {
            if let Some(keyboard) = update.keyboard {
                let request = PanelRequest::SetKeyboard(id, keyboard);
                self.request(PlatformRequest::Panel(request))?;
            }
            if update.transaction == Transaction::Committed {
                let sink = self.actors.scene.sink(id, None);
                if send_surface_state(sink, &self.surfaces, id, [])? == FrameStatus::Open {
                    changed_states.push(id);
                }
            }
        }
        for id in changed_states {
            self.schedule(SchedulerInput::StateChanged(id));
        }
        Ok(())
    }
}

pub(super) fn opening_size(geometry: PanelGeometry) -> Size {
    RequestedExtents::of(geometry).surface_size(Size::new(OPENING_LENGTH, OPENING_LENGTH))
}

#[cfg(test)]
mod tests;
