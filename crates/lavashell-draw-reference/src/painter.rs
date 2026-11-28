// SPDX-License-Identifier: GPL-3.0-only
use crate::ReferencePrecision;
use lavashell_draw::{
    BlendMode, BlurPyramidPlan, ClipStack, DrawError, PixelCoverage, PixelRect, PrimitiveOp,
    RoundedRectShape, ShapeArena, UnitInterval, WorkingColor, WorkingImage, WorkingPixel,
    blur_region,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Painter {
    pub(crate) precision: ReferencePrecision,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GroupComposite {
    pub(crate) opacity: UnitInterval,
    pub(crate) blend: BlendMode,
    pub(crate) blur: Option<BlurPyramidPlan>,
    pub(crate) clip: Option<ClipStack>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Backdrop<'shape> {
    pub(crate) region: &'shape RoundedRectShape,
    pub(crate) clip: Option<ClipStack>,
    pub(crate) plan: BlurPyramidPlan,
    pub(crate) tint: Option<WorkingColor>,
    pub(crate) written: PixelRect,
}

fn pixel_center(coordinate: u32) -> f64 {
    f64::from(coordinate) + 0.5
}

impl Painter {
    fn store(self, pixel: WorkingPixel) -> Result<WorkingPixel, DrawError> {
        match self.precision {
            ReferencePrecision::ExactF64 => Ok(pixel),
            ReferencePrecision::WorkingRgba16F => pixel.quantize_f16(),
        }
    }

    pub(crate) fn fill(
        self,
        image: &mut WorkingImage,
        area: PixelRect,
        color: WorkingColor,
    ) -> Result<(), DrawError> {
        if let Some(region) = area.pixel_range(image.extent()) {
            image.fill(&region, self.store(color.to_premultiplied())?);
        }
        Ok(())
    }

    pub(crate) fn draw_op(
        self,
        image: &mut WorkingImage,
        op: &PrimitiveOp,
        shapes: &ShapeArena,
        area: PixelRect,
    ) -> Result<(), DrawError> {
        let Some(region) = (op.visible_bounds())
            .and_then(|bounds| bounds.intersect(area))
            .and_then(|drawn| drawn.pixel_range(image.extent()))
        else {
            return Ok(());
        };
        let coverage = PixelCoverage::of_primitive(op, shapes);
        for y in region.rows.clone() {
            let row = coverage.row(y);
            for x in region.columns.clone() {
                let covered = row.at(x);
                if covered > 0.0 {
                    let pixel = image.pixel_mut(x, y);
                    let source = op.sample(pixel_center(x), pixel_center(y));
                    *pixel = self.store(op.blend_over(source, *pixel, covered))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn blur_backdrop(
        self,
        image: &mut WorkingImage,
        backdrop: Backdrop<'_>,
        shapes: &ShapeArena,
    ) -> Result<(), DrawError> {
        let Some(range) = backdrop.written.pixel_range(image.extent()) else {
            return Ok(());
        };
        let blurred = blur_region(image, backdrop.plan, &range)?;
        let coverage = PixelCoverage::of_region(backdrop.region, backdrop.clip, shapes);
        let tint = backdrop.tint.map(WorkingColor::to_premultiplied);
        for y in range.rows.clone() {
            let row = coverage.row(y);
            for x in range.columns.clone() {
                let covered = row.at(x);
                if covered > 0.0 {
                    let backdrop = blurred.pixel(x, y);
                    let tinted = tint.map_or(backdrop, |tint| {
                        BlendMode::SrcOver.apply_full(tint, backdrop)
                    });
                    let pixel = image.pixel_mut(x, y);
                    *pixel = self.store(BlendMode::Src.apply(tinted, *pixel, covered))?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn composite(
        self,
        destination: &mut WorkingImage,
        source: &WorkingImage,
        composite: GroupComposite,
        shapes: &ShapeArena,
        area: PixelRect,
    ) -> Result<(), DrawError> {
        let Some(range) = area.pixel_range(destination.extent()) else {
            return Ok(());
        };
        let blurred = (composite.blur)
            .map(|plan| blur_region(source, plan, &range))
            .transpose()?;
        let clip = composite
            .clip
            .map(|clip| PixelCoverage::of_clip(clip, shapes));
        for y in range.rows.clone() {
            let clip_row = clip.as_ref().map(|clip| clip.row(y));
            for x in range.columns.clone() {
                let layer = blurred
                    .as_ref()
                    .map_or_else(|| source.pixel(x, y), |blurred| blurred.pixel(x, y));
                let pixel = destination.pixel_mut(x, y);
                let drawn = composite
                    .blend
                    .apply_full(layer * composite.opacity.get(), *pixel);
                let clipped = clip_row
                    .as_ref()
                    .map_or(drawn, |row| pixel.lerp(drawn, row.at(x)));
                *pixel = self.store(clipped)?;
            }
        }
        Ok(())
    }
}
