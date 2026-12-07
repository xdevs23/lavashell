// SPDX-License-Identifier: GPL-3.0-only
mod field_tiles;
mod fields;
mod geometry;
mod glyphs;
mod gradient;
mod images;
mod layers;
mod leaf_inputs;
mod leaves;
mod needs;
mod outlines;
mod path_tile_cache;
mod path_tiles;
mod program;
mod range;
mod runs;
mod shadow;

pub(crate) use field_tiles::{BLENDED_MEMBER_COUNT, FIELD_TILE_LEVELS, FIELD_TILE_PIXELS};
pub(crate) use path_tiles::PATH_TILE_PIXELS;

use crate::error::{CountedValue, VulkanDrawError};
use crate::frame_root::RootInputs;
use crate::glyph_pages::MaskUpload;
use crate::instance_space::InstanceSpace;
use crate::pipelines::Pipelines;
use crate::records::{InstanceRecord, floats};
use crate::staged_uploads::StagedBytes;
use crate::steps::{PassClear, PassStart, Step};
use crate::uploaded_images::ImageUse;
use lavashell_draw::{
    DrawError, ExecutionPlan, ExternalImageId, FramesInFlight, GlyphAtlas, PassKind, PixelExtent,
    PixelRange, Placement, ShapeArena, TimingLabel, WorkingColor,
};
use lavashell_vulkan::{BufferOffsetAlignment, BufferRangeCopy};
use leaf_inputs::LeafInput;
pub(crate) use leaves::PackedLeaf;
use leaves::PlacedLeaf;
pub(crate) use path_tile_cache::PathTileCache;
use range::{RangePack, stage_words};
use runs::PassPieces;
pub(crate) use runs::PieceRouting;
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TimedSpan {
    pub(crate) label: TimingLabel,
    pub(crate) steps: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RangeId {
    Frame,
    Leaf(usize),
}

struct OrderEntry {
    range: RangeId,
    instance: u32,
}

pub(crate) struct FrameData {
    range: RangePack,
    leaf_range: RangePack,
    leaves: Vec<PlacedLeaf>,
    order: Vec<OrderEntry>,
    pass_pieces: PassPieces,
    pub(crate) instance_order: Vec<u32>,
    pub(crate) steps: Vec<Step>,
    pub(crate) staged_bytes: StagedBytes,
    pub(crate) space_writes: Vec<BufferRangeCopy>,
    space_blocks: usize,
    pub(crate) mask_uploads: Vec<MaskUpload>,
    pub(crate) image_uses: Vec<ImageUse>,
    pub(crate) external_uses: Vec<ExternalImageId>,
    pub(crate) timed_spans: Vec<TimedSpan>,
}

pub(crate) struct FrameShading<'frame> {
    pub(crate) pipelines: &'frame Pipelines,
    pub(crate) routing: PieceRouting<'frame>,
}

pub(crate) struct SurfacePacking<'surface> {
    pub(crate) atlas: &'surface mut GlyphAtlas,
    pub(crate) space: &'surface mut InstanceSpace,
    pub(crate) path_tiles: &'surface mut PathTileCache,
}

struct Packing<'frame> {
    data: &'frame mut FrameData,
    target: RangeId,
    atlas: &'frame mut GlyphAtlas,
    path_tiles: &'frame mut PathTileCache,
    shapes: &'frame ShapeArena,
    extent: PixelExtent,
    pipelines: &'frame Pipelines,
    routing: PieceRouting<'frame>,
    root: RootInputs<'frame>,
    inputs: Vec<LeafInput>,
}

impl FrameData {
    pub(crate) fn new(staging: BufferOffsetAlignment) -> Self {
        Self {
            range: RangePack::default(),
            leaf_range: RangePack::default(),
            leaves: Vec::new(),
            order: Vec::new(),
            pass_pieces: PassPieces::default(),
            instance_order: Vec::new(),
            steps: Vec::new(),
            staged_bytes: StagedBytes::new(staging),
            space_writes: Vec::new(),
            space_blocks: 0,
            mask_uploads: Vec::new(),
            image_uses: Vec::new(),
            external_uses: Vec::new(),
            timed_spans: Vec::new(),
        }
    }

    pub(crate) fn pack(
        &mut self,
        plan: &ExecutionPlan,
        shading: FrameShading<'_>,
        root: RootInputs<'_>,
        mut surface: SurfacePacking<'_>,
        progress: FramesInFlight,
    ) -> Result<(), DrawError> {
        let packed = self.pack_frame(plan, shading, root, &mut surface, progress);
        surface.path_tiles.forget_unused();
        packed
    }

    fn pack_frame(
        &mut self,
        plan: &ExecutionPlan,
        shading: FrameShading<'_>,
        root: RootInputs<'_>,
        surface: &mut SurfacePacking<'_>,
        progress: FramesInFlight,
    ) -> Result<(), DrawError> {
        self.leaves.clear();
        self.order.clear();
        self.instance_order.clear();
        self.steps.clear();
        self.staged_bytes.clear();
        self.space_writes.clear();
        self.mask_uploads.clear();
        self.image_uses.clear();
        self.external_uses.clear();
        self.timed_spans.clear();
        let mut packing = Packing {
            data: self,
            target: RangeId::Frame,
            atlas: &mut *surface.atlas,
            path_tiles: &mut *surface.path_tiles,
            shapes: plan.shapes(),
            extent: plan.extent(),
            pipelines: shading.pipelines,
            routing: shading.routing,
            root,
            inputs: Vec::new(),
        };
        packing.place_leaves(plan, surface.space)?;
        packing.data.range.restart(surface.space.end());
        for pass in plan.passes() {
            let first = packing.data.steps.len();
            match pass {
                PassKind::Geometry(geometry) => packing.geometry(geometry, plan)?,
                PassKind::BackdropBlur(backdrop) => packing.backdrop(backdrop)?,
                PassKind::CompositeTarget(composite) => packing.composite(composite)?,
            }
            let steps = first..packing.data.steps.len();
            packing.data.time(pass.timing_labels(), steps);
        }
        let leaves = std::mem::take(&mut packing.data.leaves);
        let headers = packing.leaf_headers(&leaves)?;
        packing.data.resolve_instance_order(&leaves)?;
        packing.stage_leaves(leaves, headers, surface.space, progress)?;
        stage_words(
            &mut self.staged_bytes,
            &mut self.space_writes,
            self.range.words.at(),
            self.range.image(),
        )?;
        self.space_blocks = self.range.end_block();
        Ok(())
    }

    fn resolve_instance_order(&mut self, leaves: &[PlacedLeaf]) -> Result<(), VulkanDrawError> {
        for entry in &self.order {
            let first = self.range_of(leaves, entry.range).first_instance()?;
            let instance =
                (first.checked_add(entry.instance)).ok_or(VulkanDrawError::TooLarge {
                    value: CountedValue::InstanceCount,
                })?;
            self.instance_order.push(instance);
        }
        Ok(())
    }

    fn time(&mut self, labels: &[TimingLabel], steps: Range<usize>) {
        if steps.is_empty() {
            return;
        }
        for &label in labels {
            match (self.timed_spans.iter_mut()).find(|span| span.label == label) {
                Some(span) => span.steps.end = steps.end,
                None => self.timed_spans.push(TimedSpan {
                    label,
                    steps: steps.clone(),
                }),
            }
        }
    }

    fn range_of<'a>(&'a self, leaves: &'a [PlacedLeaf], range: RangeId) -> &'a RangePack {
        match range {
            RangeId::Frame => &self.range,
            RangeId::Leaf(index) => leaves[index].range(),
        }
    }

    pub(crate) fn clear_over_host_pixels(&self) -> Option<(usize, &PassClear)> {
        self.steps.iter().find_map(|step| match step {
            Step::Geometry {
                target,
                start: Some(PassStart::OverHostPixels(clear)),
                ..
            } => Some((*target, clear)),
            _ => None,
        })
    }

    pub(crate) const fn space_bytes(&self) -> usize {
        self.space_blocks * size_of::<InstanceRecord>()
    }

    pub(crate) fn uploaded_bytes(&self) -> usize {
        size_of_val(self.instance_order.as_slice()) + self.staged_bytes.len()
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

fn local_edges(range: &PixelRange, placement: Placement) -> [f64; 4] {
    let [x, y] = placement.offset().map(f64::from);
    let [left, top, right, bottom] = range_edges(range);
    [left - x, top - y, right - x, bottom - y]
}

fn premultiplied(color: WorkingColor) -> Result<[f32; 4], DrawError> {
    floats(color.to_premultiplied().channels())
}

fn order_pieces(
    order: &mut Vec<OrderEntry>,
    pieces: impl IntoIterator<Item = (RangeId, Range<u32>)>,
) -> Result<Range<u32>, VulkanDrawError> {
    let first = instance_count(order.len())?;
    order.extend(pieces.into_iter().flat_map(|(range, instances)| {
        instances.map(move |instance| OrderEntry { range, instance })
    }));
    Ok(first..instance_count(order.len())?)
}

fn instance_count(length: usize) -> Result<u32, VulkanDrawError> {
    u32::try_from(length).map_err(VulkanDrawError::range(CountedValue::InstanceCount))
}

impl Packing<'_> {
    fn range(&mut self) -> &mut RangePack {
        match self.target {
            RangeId::Frame => &mut self.data.range,
            RangeId::Leaf(_) => &mut self.data.leaf_range,
        }
    }

    fn pack_instances(
        &mut self,
        records: impl IntoIterator<Item = InstanceRecord>,
    ) -> Result<Range<u32>, VulkanDrawError> {
        let instances = &mut self.range().instances;
        let first = instance_count(instances.len())?;
        instances.extend(records);
        Ok(first..instance_count(instances.len())?)
    }

    fn order(
        &mut self,
        range: RangeId,
        instances: Range<u32>,
    ) -> Result<Range<u32>, VulkanDrawError> {
        order_pieces(&mut self.data.order, [(range, instances)])
    }

    fn push_instances(
        &mut self,
        records: impl IntoIterator<Item = InstanceRecord>,
    ) -> Result<Range<u32>, VulkanDrawError> {
        let instances = self.pack_instances(records)?;
        self.order(self.target, instances)
    }
}

#[cfg(test)]
mod tests;
