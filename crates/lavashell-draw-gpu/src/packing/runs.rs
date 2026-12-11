// SPDX-License-Identifier: GPL-3.0-only
use super::RangeId;
use super::drawn_quads::DrawnQuads;
use crate::error::GpuDrawError;
use crate::frame_inputs::ExternalSamplingKey;
use crate::glyph_pages::AtlasPage;
use crate::steps::{DrawRun, GeometryRun, ImageTexture, Shading};
use crate::workload::{DrawnShading, WorkloadTracker};
use drawn_pixels::{DrawnPixels, common_pixels, finest_cell_side};
use lavashell_draw::{BlendMode, PixelExtent, PixelRange, PixelRect, ProgramId};
use lavashell_draw_shaders::{
    BlendRoute, Brushing, Coverage, DualSource, ExternalBrushing, Partition, ProgramBrushing,
    ShaderFeatures, ShaderGroup,
};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::ops::Range;

mod drawn_pixels;

#[derive(Clone, Debug)]
pub(super) struct RunPiece<Sampling> {
    pub(super) coverage: Coverage,
    pub(super) source: PieceSource<Sampling>,
    pub(super) drawn: DrawnQuads,
    pub(super) range: RangeId,
    pub(super) instances: Range<u32>,
    pub(super) needs: ShaderFeatures,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum PieceSource<Sampling> {
    Brushed {
        mask: Option<AtlasPage>,
        image: Option<ImageTexture<Sampling>>,
    },
    Program(ProgramId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BatchId(usize);

#[derive(Debug)]
struct PassBatch {
    mode: BlendMode,
    reads: Option<PixelRange>,
}

#[derive(Debug)]
enum PassItem<Sampling> {
    Piece {
        batch: BatchId,
        piece: RunPiece<Sampling>,
    },
    Closed(Box<GeometryRun<Sampling>>),
}

#[derive(Debug)]
pub(super) struct PassPieces<Sampling> {
    batches: Vec<PassBatch>,
    items: Vec<PassItem<Sampling>>,
    drawn_rects: Vec<PixelRect>,
    drawn_pixels: DrawnPixels,
    planned: Vec<PlannedRun<Sampling>>,
    runs_by_key: HashMap<RunKey<Sampling>, Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunKey<Sampling> {
    route: BlendRoute,
    source: PieceSource<Sampling>,
    shading: Shading<Sampling>,
}

#[derive(Debug)]
struct OpenRun<Sampling> {
    key: RunKey<Sampling>,
    batch: BatchId,
    pieces: Vec<(RangeId, Range<u32>)>,
    drawn: Option<PixelRect>,
}

#[derive(Debug)]
enum PlannedRun<Sampling> {
    Open(Box<OpenRun<Sampling>>),
    Closed(Box<GeometryRun<Sampling>>),
}

pub struct PieceRouting<'frame> {
    pub partition: &'frame Partition,
    pub workload: Option<&'frame mut WorkloadTracker>,
}

struct RunPlanner<'pass, Sampling> {
    extent: PixelExtent,
    partition: &'pass Partition,
    workload: Option<&'pass mut WorkloadTracker>,
    earlier: Option<(BlendRoute, PieceSource<Sampling>, ShaderFeatures)>,
    drawn_in_the_pass: &'pass [PixelRect],
    finest_cell_side: Option<NonZeroU32>,
    dual_source: DualSource,
    runs: &'pass mut Vec<PlannedRun<Sampling>>,
    runs_by_key: &'pass mut HashMap<RunKey<Sampling>, Vec<usize>>,
    drawn: &'pass mut DrawnPixels,
}

impl<Sampling> Default for PassPieces<Sampling> {
    fn default() -> Self {
        Self {
            batches: Vec::new(),
            items: Vec::new(),
            drawn_rects: Vec::new(),
            drawn_pixels: DrawnPixels::default(),
            planned: Vec::new(),
            runs_by_key: HashMap::new(),
        }
    }
}

impl<Sampling: ExternalSamplingKey> PieceSource<Sampling> {
    fn shading(&self, group: ShaderGroup) -> Shading<Sampling> {
        match self {
            Self::Program(program) => Shading::Program(*program, ProgramBrushing::Covered),
            Self::Brushed { mask, image } => match image {
                Some(ImageTexture::External { sampling, .. }) => {
                    let brushing = match mask {
                        Some(_page) => ExternalBrushing::GlyphImage,
                        None => ExternalBrushing::Image,
                    };
                    Shading::External(brushing, *sampling)
                }
                Some(ImageTexture::Atlas(_page)) => {
                    let brushing = match mask {
                        Some(_mask_page) => Brushing::GlyphRamp,
                        None => Brushing::Ramp,
                    };
                    Shading::Built(brushing, group)
                }
                Some(ImageTexture::Uploaded(_image)) => {
                    Shading::Built(Brushing::sampling(mask.is_some(), true), group)
                }
                None => Shading::Built(Brushing::sampling(mask.is_some(), false), group),
            },
        }
    }

    fn textures(self) -> (Option<AtlasPage>, Option<ImageTexture<Sampling>>) {
        match self {
            Self::Brushed { mask, image } => (mask, image),
            Self::Program(_) => (None, None),
        }
    }
}

impl<Sampling: ExternalSamplingKey> OpenRun<Sampling> {
    fn pixels_read(&self, batch: &PassBatch, extent: PixelExtent) -> Option<PixelRange> {
        let reads = (batch.reads.as_ref()).filter(|_| self.key.route.reads_destination())?;
        common_pixels(&self.drawn?.pixel_range(extent)?, reads)
    }

    fn scissor(&self, extent: PixelExtent, pass_scissor: &PixelRange) -> Option<PixelRange> {
        common_pixels(&self.drawn?.pixel_range(extent)?, pass_scissor)
    }
}

impl<Sampling: ExternalSamplingKey> PassPieces<Sampling> {
    pub(super) fn start_batch(&mut self, mode: BlendMode, reads: Option<PixelRange>) -> BatchId {
        self.batches.push(PassBatch { mode, reads });
        BatchId(self.batches.len() - 1)
    }

    pub(super) fn add(&mut self, batch: BatchId, piece: RunPiece<Sampling>) {
        if !piece.instances.is_empty() {
            self.items.push(PassItem::Piece { batch, piece });
        }
    }

    pub(super) fn add_closed(&mut self, run: GeometryRun<Sampling>) {
        self.items.push(PassItem::Closed(Box::new(run)));
    }

    pub(super) fn plan_runs(
        &mut self,
        extent: PixelExtent,
        scissor: &PixelRange,
        dual_source: DualSource,
        routing: &mut PieceRouting<'_>,
        mut order: impl FnMut(Vec<(RangeId, Range<u32>)>) -> Result<Range<u32>, GpuDrawError>,
    ) -> Result<Vec<GeometryRun<Sampling>>, GpuDrawError> {
        let Self {
            batches,
            items,
            drawn_rects,
            drawn_pixels,
            planned,
            runs_by_key,
        } = self;
        drawn_rects.clear();
        for item in items.iter() {
            if let PassItem::Piece { piece, .. } = item {
                drawn_rects.extend_from_slice(piece.drawn.as_slice());
            }
        }
        let mut planner = RunPlanner {
            extent,
            partition: routing.partition,
            workload: routing.workload.as_deref_mut(),
            earlier: None,
            drawn_in_the_pass: drawn_rects,
            finest_cell_side: None,
            dual_source,
            runs: planned,
            runs_by_key,
            drawn: drawn_pixels,
        };
        planner.close_runs()?;
        for item in items.drain(..) {
            match item {
                PassItem::Piece { batch, piece } => {
                    planner.add(batch, &batches[batch.0], piece)?;
                }
                PassItem::Closed(run) => planner.add_closed(run)?,
            }
        }
        let mut runs = Vec::with_capacity(planned.len());
        for run in planned.drain(..) {
            match run {
                PlannedRun::Closed(run) => runs.push(*run),
                PlannedRun::Open(run) => {
                    let Some(scissor) = run.scissor(extent, scissor) else {
                        continue;
                    };
                    let batch = &batches[run.batch.0];
                    let reads = run.pixels_read(batch, extent);
                    let (mask, image) = run.key.source.textures();
                    runs.push(GeometryRun::Draw(DrawRun {
                        shading: run.key.shading,
                        mode: batch.mode,
                        route: run.key.route,
                        instances: order(run.pieces)?,
                        reads,
                        scissor,
                        mask,
                        image,
                    }));
                }
            }
        }
        batches.clear();
        Ok(runs)
    }
}

impl<Sampling: ExternalSamplingKey> RunPlanner<'_, Sampling> {
    fn add(
        &mut self,
        batch: BatchId,
        of_batch: &PassBatch,
        piece: RunPiece<Sampling>,
    ) -> Result<(), GpuDrawError> {
        let route = self.dual_source.route(of_batch.mode, piece.coverage);
        let shading = (piece.source).shading(self.partition.group_of(piece.needs));
        self.count_workload(route, &piece, shading);
        let key = RunKey {
            route,
            source: piece.source,
            shading,
        };
        let reads_destination = key.route.reads_destination();
        let joined = if reads_destination {
            self.reading_run_to_join(&key, batch, &piece.drawn)?
        } else {
            self.joinable_run(&key, &piece.drawn)?
        };
        let at = match joined {
            Some(at) => at,
            None if reads_destination => {
                self.close_runs()?;
                self.open(key, batch)
            }
            None => self.open(key, batch),
        };
        if let Some(PlannedRun::Open(run)) = self.runs.get_mut(at) {
            run.pieces.push((piece.range, piece.instances));
            run.drawn =
                (run.drawn.into_iter().chain(piece.drawn.bounds())).reduce(PixelRect::union);
        }
        for &rect in piece.drawn.as_slice() {
            self.drawn.add(rect, at);
        }
        Ok(())
    }

    fn count_workload(
        &mut self,
        route: BlendRoute,
        piece: &RunPiece<Sampling>,
        shading: Shading<Sampling>,
    ) {
        let Some(workload) = self.workload.as_deref_mut() else {
            return;
        };
        let Shading::Built(brushing, _group_follows_from_the_counted_needs) = shading else {
            self.earlier = None;
            return;
        };
        let needs = piece.needs;
        let drawn_shading = DrawnShading {
            brushing,
            route,
            needs,
        };
        let rects = piece.drawn.as_slice();
        if rects.is_empty() {
            workload.count_drawn(drawn_shading, None);
        } else {
            for &rect in rects {
                let pixels = rect.pixel_range(self.extent);
                workload.count_drawn(drawn_shading, pixels.as_ref());
            }
        }
        if let Some((earlier_route, earlier_source, earlier_needs)) = &self.earlier
            && *earlier_route == route
            && *earlier_source == piece.source
        {
            workload.count_adjacent(*earlier_needs, needs);
        }
        self.earlier = Some((route, piece.source.clone(), needs));
    }

    fn add_closed(&mut self, run: Box<GeometryRun<Sampling>>) -> Result<(), GpuDrawError> {
        self.earlier = None;
        self.runs.push(PlannedRun::Closed(run));
        self.close_runs()
    }

    fn last_open_run_of(&self, key: &RunKey<Sampling>) -> Option<(usize, &OpenRun<Sampling>)> {
        let last = self.runs.len().checked_sub(1)?;
        match &self.runs[last] {
            PlannedRun::Open(run) if run.key == *key => Some((last, run)),
            PlannedRun::Open(_) | PlannedRun::Closed(_) => None,
        }
    }

    fn reading_run_to_join(
        &mut self,
        key: &RunKey<Sampling>,
        batch: BatchId,
        drawn: &DrawnQuads,
    ) -> Result<Option<usize>, GpuDrawError> {
        let Some(last) = (self.last_open_run_of(key))
            .filter(|(_, run)| run.batch == batch)
            .map(|(last, _)| last)
        else {
            return Ok(None);
        };
        let drawn_over = self.last_run_over(drawn)? == Some(last);
        Ok((!drawn_over).then_some(last))
    }

    fn joinable_run(
        &mut self,
        key: &RunKey<Sampling>,
        drawn: &DrawnQuads,
    ) -> Result<Option<usize>, GpuDrawError> {
        let Some(candidates) = self.runs_by_key.get(key) else {
            return Ok(None);
        };
        if let &[only] = candidates.as_slice()
            && only + 1 == self.runs.len()
        {
            return Ok(Some(only));
        }
        let min_index = self.last_run_over(drawn)?.unwrap_or(0);
        Ok(self.runs_by_key.get(key).and_then(|candidates| {
            let at = candidates.partition_point(|&idx| idx < min_index);
            candidates.get(at).copied()
        }))
    }

    fn last_run_over(&mut self, drawn: &DrawnQuads) -> Result<Option<usize>, GpuDrawError> {
        let rects = drawn.as_slice();
        if rects.is_empty() {
            return Ok(None);
        }
        let finest_cell_side = match self.finest_cell_side {
            Some(side) => side,
            None => *(self.finest_cell_side)
                .insert(finest_cell_side(self.drawn_in_the_pass, self.extent)?),
        };
        let mut last = None;
        for &rect in rects {
            if let Some(run) = (self.drawn).last_run_over(rect, self.extent, finest_cell_side)? {
                last = last.max(Some(run));
            }
        }
        Ok(last)
    }

    fn open(&mut self, key: RunKey<Sampling>, batch: BatchId) -> usize {
        let at = self.runs.len();
        self.runs_by_key.entry(key.clone()).or_default().push(at);
        self.runs.push(PlannedRun::Open(Box::new(OpenRun {
            key,
            batch,
            pieces: Vec::new(),
            drawn: None,
        })));
        at
    }

    fn close_runs(&mut self) -> Result<(), GpuDrawError> {
        self.runs_by_key.clear();
        self.drawn.clear()
    }
}

#[cfg(test)]
mod tests;
