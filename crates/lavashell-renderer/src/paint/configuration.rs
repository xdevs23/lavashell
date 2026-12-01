// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::{PerSurface, SurfaceId};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct Configuration {
    painted_since_change: Option<BTreeSet<SurfaceId>>,
}

impl Configuration {
    pub fn invalidate(&mut self) {
        self.painted_since_change = Some(BTreeSet::new());
    }

    pub fn needs_reconstruction(&self, surface: SurfaceId) -> bool {
        (self.painted_since_change.as_ref()).is_some_and(|painted| !painted.contains(&surface))
    }

    pub fn painted(&mut self, surface: SurfaceId) {
        if let Some(painted) = &mut self.painted_since_change {
            let _newly_painted = painted.insert(surface);
        }
    }

    pub fn clear(&mut self) {
        if let Some(painted) = &mut self.painted_since_change {
            painted.clear();
        }
    }
}

impl PerSurface for Configuration {
    fn forget_surface(&mut self, surface: SurfaceId) {
        if let Some(painted) = &mut self.painted_since_change {
            let _was_painted = painted.remove(&surface);
        }
    }
}

impl crate::Painter {
    pub(crate) fn invalidate_paint_configuration(&mut self) {
        self.clear_packet_cache();
        self.paint_configuration.invalidate();
    }
}
