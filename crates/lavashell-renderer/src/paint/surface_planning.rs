// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::{PerSurface, SurfaceId};
use lavashell_draw::{DrawError, ExecutionPlan, FrameSceneRef, PathCache, PlanningScratch};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct SurfacePlanning {
    scratch: PlanningScratch,
    paths: HashMap<SurfaceId, PathCache>,
}

impl SurfacePlanning {
    pub(super) fn plan_into(
        &mut self,
        surface: SurfaceId,
        scene: FrameSceneRef<'_>,
        out: &mut ExecutionPlan,
    ) -> Result<(), DrawError> {
        let paths = self.paths.entry(surface).or_default();
        self.scratch.plan_into(scene, paths, out)
    }
}

impl PerSurface for SurfacePlanning {
    fn forget_surface(&mut self, surface: SurfaceId) {
        drop(self.paths.remove(&surface));
    }
}
