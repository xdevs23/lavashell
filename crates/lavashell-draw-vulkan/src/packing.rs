// SPDX-License-Identifier: GPL-3.0-only
mod geometry;
mod gradient;
mod layers;
mod outlines;
mod shadow;

use crate::blend_route::DualSourceBlending;
use crate::error::{CountedValue, VulkanDrawError};
use crate::records::{InstanceRecord, Words, floats};
use crate::steps::Step;
use lavashell_draw::{
    ClipStack, DrawError, ExecutionPlan, PassKind, PixelExtent, PixelRange, ShapeArena, ShapeId,
    WorkingColor,
};
use std::collections::HashMap;
use std::ops::Range;

#[derive(Default)]
pub(crate) struct FrameData {
    pub(crate) instances: Vec<InstanceRecord>,
    pub(crate) outlines: Vec<Words>,
    pub(crate) paints: Vec<Words>,
    pub(crate) steps: Vec<Step>,
    outline_at: HashMap<ShapeId, u32>,
    clips_at: HashMap<ClipStack, u32>,
}

struct Packing<'frame> {
    data: &'frame mut FrameData,
    shapes: &'frame ShapeArena,
    extent: PixelExtent,
    dual_source: DualSourceBlending,
}

impl FrameData {
    pub(crate) fn pack(
        &mut self,
        plan: &ExecutionPlan,
        dual_source: DualSourceBlending,
    ) -> Result<(), DrawError> {
        self.instances.clear();
        self.outlines.clear();
        self.paints.clear();
        self.steps.clear();
        self.outline_at.clear();
        self.clips_at.clear();
        let mut packing = Packing {
            data: self,
            shapes: plan.shapes(),
            extent: plan.extent(),
            dual_source,
        };
        for pass in plan.passes() {
            match pass {
                PassKind::Geometry(geometry) => packing.geometry(geometry, plan)?,
                PassKind::BackdropBlur(backdrop) => packing.backdrop(backdrop)?,
                PassKind::CompositeTarget(composite) => packing.composite(composite)?,
            }
        }
        Ok(())
    }

    pub(crate) fn uploaded_bytes(&self) -> usize {
        size_of_val(self.instances.as_slice())
            + size_of_val(self.outlines.as_slice())
            + size_of_val(self.paints.as_slice())
    }
}

fn entry_count(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::RecordEntries))
}

fn range_edges(range: &PixelRange) -> [f64; 4] {
    [
        f64::from(range.columns.start),
        f64::from(range.rows.start),
        f64::from(range.columns.end),
        f64::from(range.rows.end),
    ]
}

fn premultiplied(color: WorkingColor) -> Result<[f32; 4], DrawError> {
    floats(color.to_premultiplied().channels())
}

impl Packing<'_> {
    fn next_instance(&self) -> Result<u32, VulkanDrawError> {
        u32::try_from(self.data.instances.len())
            .map_err(VulkanDrawError::range(CountedValue::InstanceCount))
    }

    fn push_instances(
        &mut self,
        records: impl IntoIterator<Item = InstanceRecord>,
    ) -> Result<Range<u32>, VulkanDrawError> {
        let first = self.next_instance()?;
        self.data.instances.extend(records);
        Ok(first..self.next_instance()?)
    }
}

#[cfg(test)]
mod tests;
