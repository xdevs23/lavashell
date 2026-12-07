// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{
    DrawError, ExecutionPlan, PassKind, PixelExtent, PixelRange, PixelRect, PrimitiveOp,
    PrimitiveShape, TargetStart,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteCounts {
    extent: PixelExtent,
    targets: Vec<Vec<u32>>,
}

fn rects_written_by(op: &PrimitiveOp) -> Result<Vec<PixelRect>, DrawError> {
    let Some(visible) = op.visible_bounds() else {
        return Ok(Vec::new());
    };
    match op.shape() {
        PrimitiveShape::Glyphs(glyphs) => (glyphs.reach_of_each_glyph())
            .filter_map(|reach| {
                (reach.map(|reach| op.placement().visible(reach)?.intersect(visible))).transpose()
            })
            .collect(),
        PrimitiveShape::RoundedRect(_)
        | PrimitiveShape::Band { .. }
        | PrimitiveShape::Field(_)
        | PrimitiveShape::Path(_)
        | PrimitiveShape::Shadow { .. } => Ok(vec![visible]),
    }
}

impl WriteCounts {
    pub fn of(plan: &ExecutionPlan) -> Result<Self, DrawError> {
        let extent = plan.extent();
        let mut counts = Self {
            extent,
            targets: vec![vec![0; extent.pixel_range().pixel_count()]],
        };
        counts.add_frame(plan)?;
        Ok(counts)
    }

    pub fn add_frame(&mut self, plan: &ExecutionPlan) -> Result<(), DrawError> {
        if plan.extent() != self.extent {
            return Err(DrawError::TargetExtentMismatch {
                plan: plan.extent(),
                target: self.extent,
            });
        }
        let pixels = self.extent.pixel_range().pixel_count();
        self.targets.truncate(1);
        self.targets
            .resize(plan.offscreen_target_count() + 1, vec![0; pixels]);
        for pass in plan.passes() {
            self.count_pass(pass, plan)?;
        }
        Ok(())
    }

    #[must_use]
    pub fn at(&self, x: u32, y: u32) -> u32 {
        self.targets[0][self.extent.pixel_index(x, y)]
    }

    fn count_pass(&mut self, pass: &PassKind, plan: &ExecutionPlan) -> Result<(), DrawError> {
        let extent = self.extent;
        match pass {
            PassKind::Geometry(geometry) => {
                let target = geometry.target().slot();
                match geometry.start() {
                    Some(TargetStart::FrameClear(_) | TargetStart::Clear(_)) => {
                        self.update(target, geometry.scissor(), |_| 1);
                    }
                    Some(TargetStart::CopyOf(source)) => {
                        self.copy(source.slot(), target, geometry.scissor());
                    }
                    None => {}
                }
                let ops = (plan.batches_of(geometry).iter()).flat_map(|batch| plan.ops_of(batch));
                for op in ops {
                    for rect in rects_written_by(op)? {
                        if let Some(rect) = rect.intersect(geometry.scissor()) {
                            self.update(target, rect, |count| count + 1);
                        }
                    }
                }
            }
            PassKind::BackdropBlur(backdrop) => {
                if let Some(written) = backdrop.written().pixel_range(extent) {
                    let target = backdrop.target().slot();
                    let read = backdrop.plan().read_region(&written, extent)?;
                    let most = self.most_within(target, &read);
                    self.update(target, backdrop.written(), |_| most + 1);
                }
            }
            PassKind::CompositeTarget(composite) => {
                if let Some(bounds) = composite.bounds().pixel_range(extent) {
                    let (source, destination) =
                        (composite.source().slot(), composite.destination().slot());
                    let blurred = (composite.blur())
                        .map(|plan| plan.read_region(&bounds, extent))
                        .transpose()?
                        .map(|read| self.most_within(source, &read));
                    for (x, y) in bounds.pixels() {
                        let at = extent.pixel_index(x, y);
                        let read = blurred.unwrap_or(self.targets[source][at]);
                        self.targets[destination][at] += read + 1;
                    }
                }
            }
        }
        Ok(())
    }

    fn update(&mut self, target: usize, rect: PixelRect, count: impl Fn(u32) -> u32) {
        let Some(range) = rect.pixel_range(self.extent) else {
            return;
        };
        for (x, y) in range.pixels() {
            let at = self.extent.pixel_index(x, y);
            self.targets[target][at] = count(self.targets[target][at]);
        }
    }

    fn copy(&mut self, source: usize, target: usize, rect: PixelRect) {
        let Some(range) = rect.pixel_range(self.extent) else {
            return;
        };
        for (x, y) in range.pixels() {
            let at = self.extent.pixel_index(x, y);
            self.targets[target][at] = self.targets[source][at];
        }
    }

    fn most_within(&self, target: usize, range: &PixelRange) -> u32 {
        (range.pixels())
            .map(|(x, y)| self.targets[target][self.extent.pixel_index(x, y)])
            .max()
            .unwrap_or(0)
    }
}
