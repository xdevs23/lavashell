// SPDX-License-Identifier: GPL-3.0-only
use super::StateError;
use crate::{SurfaceTarget, VulkanWindow};
use lavashell_core::prelude::{DamageTracker, PixelScale, PixelSize, Presented, Rect, Viewport};
use lavashell_core::scene::tree::TreeId;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{Attach, FrameOutcome, Reattach, SurfaceContents};
use lavashell_renderer::effect_registry::QualityChange;

#[cfg(test)]
mod tests;

pub(super) struct AttachedSurface<C> {
    pub window: VulkanWindow,
    pub target: SurfaceTarget,
    pub control: C,
    pub outline: Option<skia_safe::Path>,
    pub damage: SurfaceDamage,
}

impl<C> AttachedSurface<C> {
    pub fn new(window: VulkanWindow, target: SurfaceTarget, control: C) -> Self {
        Self {
            window,
            target,
            control,
            outline: None,
            damage: SurfaceDamage::default(),
        }
    }

    pub fn into_reattach(self, surface: SurfaceId) -> Reattach<C, VulkanWindow> {
        let attach = Attach {
            surface,
            alpha: self.target.alpha(),
            output: self.target.output_request(),
            hdr_metadata: self.target.metadata(),
            window: self.window,
            control: self.control,
        };
        Reattach {
            attach,
            outline: self.outline,
        }
    }

    pub fn set_outline(&mut self, outline: Option<skia_safe::Path>) {
        self.outline = outline;
        self.damage.invalidate();
    }

    pub fn damage(
        &mut self,
        shown: Presented<'_>,
        viewport: Viewport,
        physical: PixelSize,
        inputs: &PixelInputs,
    ) -> Result<Option<Rect>, StateError> {
        let target = &self.target;
        let contents = || target.contents(physical).map_err(StateError::ReadContents);
        self.damage.area(shown, viewport, inputs, contents)
    }
}

pub(super) struct PixelInputs {
    pub lineage: TreeId,
    pub scene_generation: u64,
    pub quality: QualityChange,
}

#[derive(Default)]
pub(super) struct SurfaceDamage {
    tracker: DamageTracker,
    described: Option<(TreeId, u64)>,
    scale: Option<PixelScale>,
}

impl SurfaceDamage {
    pub fn area<E>(
        &mut self,
        shown: Presented<'_>,
        viewport: Viewport,
        inputs: &PixelInputs,
        contents: impl FnOnce() -> Result<SurfaceContents, E>,
    ) -> Result<Option<Rect>, E> {
        let described = Some((inputs.lineage.clone(), inputs.scene_generation));
        if self.described != described
            || inputs.quality == QualityChange::Changed
            || contents()? == SurfaceContents::Outdated
        {
            self.invalidate();
            self.described = described;
        }
        Ok(self.tracker.damage(shown, viewport))
    }

    pub fn draw_at(&mut self, scale: PixelScale) {
        if self.scale != Some(scale) {
            self.invalidate();
            self.scale = Some(scale);
        }
    }

    pub fn forget_unless_shown(&mut self, outcome: FrameOutcome) {
        if outcome != FrameOutcome::Shown {
            self.invalidate();
        }
    }

    pub fn invalidate(&mut self) {
        self.tracker.invalidate();
        self.described = None;
    }
}
