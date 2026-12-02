// SPDX-License-Identifier: GPL-3.0-only
use super::ViewActor;
use crate::view_actor::ViewError;
use lavashell_platform::{PlatformRequest, RenderedPlatform};

impl<P: RenderedPlatform> ViewActor<P> {
    pub(super) fn publish_text_sessions(&mut self) -> Result<(), ViewError> {
        let Some(published) = &mut self.text_sessions else {
            return Ok(());
        };
        for request in published.changes(self.surfaces.records().text_sessions()) {
            self.request(PlatformRequest::TextInput(request))?;
        }
        Ok(())
    }
}
