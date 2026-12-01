// SPDX-License-Identifier: GPL-3.0-only
use super::ViewActor;
use lavashell_platform::RenderedPlatform;

impl<P: RenderedPlatform> ViewActor<P> {
    pub(super) fn provide_sent_platform(&mut self) {
        if let Some(platform) = self.facts.take_latest() {
            self.surfaces.records().provide_platform(&platform);
            self.platform = platform;
        }
    }
}
