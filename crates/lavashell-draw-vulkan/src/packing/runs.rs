// SPDX-License-Identifier: GPL-3.0-only
use super::RangeId;
use crate::blend_route::{BlendRoute, Coverage, DualSourceBlending};
use crate::error::VulkanDrawError;
use crate::glyph_pages::AtlasPage;
use crate::programs::{Brushing, ExternalBrushing, ProgramBrushing};
use crate::steps::{DrawRun, GeometryRun, ImageTexture, Shading};
use drawn_pixels::{DrawnPixels, common_pixels, finest_cell_side};
use lavashell_draw::{BlendMode, PixelExtent, PixelRange, PixelRect, ProgramId};
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::ops::Range;

mod drawn_pixels;

#[derive(Clone, Debug)]
pub(super) struct RunPiece {
    pub(super) coverage: Coverage,
    pub(super) source: PieceSource,
    pub(super) drawn: Option<PixelRect>,
    pub(super) range: RangeId,
    pub(super) instances: Range<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum PieceSource {
    Brushed {
        mask: Option<AtlasPage>,
        image: Option<ImageTexture>,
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
enum PassItem {
    Piece { batch: BatchId, piece: RunPiece },
    Closed(Box<GeometryRun>),
}

#[derive(Debug, Default)]
pub(super) struct PassPieces {
    batches: Vec<PassBatch>,
    items: Vec<PassItem>,
    drawn_rects: Vec<PixelRect>,
    drawn_pixels: DrawnPixels,
    planned: Vec<PlannedRun>,
    latest: HashMap<RunKey, usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct RunKey {
    route: BlendRoute,
    source: PieceSource,
}

#[derive(Debug)]
struct OpenRun {
    key: RunKey,
    batch: BatchId,
    pieces: Vec<(RangeId, Range<u32>)>,
    drawn: Option<PixelRect>,
}

#[derive(Debug)]
enum PlannedRun {
    Open(OpenRun),
    Closed(Box<GeometryRun>),
}

struct RunPlanner<'pass> {
    extent: PixelExtent,
    drawn_in_the_pass: &'pass [PixelRect],
    finest_cell_side: Option<NonZeroU32>,
    dual_source: DualSourceBlending,
    runs: &'pass mut Vec<PlannedRun>,
    latest: &'pass mut HashMap<RunKey, usize>,
    drawn: &'pass mut DrawnPixels,
}

impl PieceSource {
    fn shading(&self) -> Shading {
        let (mask, image) = match self {
            Self::Brushed { mask, image } => (mask, image),
            Self::Program(program) => return Shading::Program(*program, ProgramBrushing::Covered),
        };
        match (mask, image) {
            (None, None) => Shading::Built(Brushing::Shape),
            (Some(_), None) => Shading::Built(Brushing::Glyph),
            (None, Some(ImageTexture::Uploaded(_))) => Shading::Built(Brushing::Image),
            (Some(_), Some(ImageTexture::Uploaded(_))) => Shading::Built(Brushing::GlyphImage),
            (None, Some(ImageTexture::External { sampling, .. })) => {
                Shading::External(ExternalBrushing::Image, *sampling)
            }
            (Some(_), Some(ImageTexture::External { sampling, .. })) => {
                Shading::External(ExternalBrushing::GlyphImage, *sampling)
            }
        }
    }

    fn textures(self) -> (Option<AtlasPage>, Option<ImageTexture>) {
        match self {
            Self::Brushed { mask, image } => (mask, image),
            Self::Program(_) => (None, None),
        }
    }
}

impl OpenRun {
    fn pixels_read(&self, batch: &PassBatch, extent: PixelExtent) -> Option<PixelRange> {
        let reads = (batch.reads.as_ref()).filter(|_| self.key.route.reads_destination())?;
        common_pixels(&self.drawn?.pixel_range(extent)?, reads)
    }
}

impl PassPieces {
    pub(super) fn start_batch(&mut self, mode: BlendMode, reads: Option<PixelRange>) -> BatchId {
        self.batches.push(PassBatch { mode, reads });
        BatchId(self.batches.len() - 1)
    }

    pub(super) fn add(&mut self, batch: BatchId, piece: RunPiece) {
        if !piece.instances.is_empty() {
            self.items.push(PassItem::Piece { batch, piece });
        }
    }

    pub(super) fn add_closed(&mut self, run: GeometryRun) {
        self.items.push(PassItem::Closed(Box::new(run)));
    }

    pub(super) fn plan_runs(
        &mut self,
        extent: PixelExtent,
        scissor: &PixelRange,
        dual_source: DualSourceBlending,
        mut order: impl FnMut(Vec<(RangeId, Range<u32>)>) -> Result<Range<u32>, VulkanDrawError>,
    ) -> Result<Vec<GeometryRun>, VulkanDrawError> {
        let Self {
            batches,
            items,
            drawn_rects,
            drawn_pixels,
            planned,
            latest,
        } = self;
        drawn_rects.clear();
        drawn_rects.extend(items.iter().filter_map(|item| match item {
            PassItem::Piece { piece, .. } => piece.drawn,
            PassItem::Closed(_) => None,
        }));
        let mut planner = RunPlanner {
            extent,
            drawn_in_the_pass: drawn_rects,
            finest_cell_side: None,
            dual_source,
            runs: planned,
            latest,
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
        let runs = (planned.drain(..))
            .map(|run| match run {
                PlannedRun::Closed(run) => Ok(*run),
                PlannedRun::Open(run) => {
                    let batch = &batches[run.batch.0];
                    let reads = run.pixels_read(batch, extent);
                    let shading = run.key.source.shading();
                    let (mask, image) = run.key.source.textures();
                    Ok(GeometryRun::Draw(DrawRun {
                        shading,
                        mode: batch.mode,
                        route: run.key.route,
                        instances: order(run.pieces)?,
                        reads,
                        scissor: scissor.clone(),
                        mask,
                        image,
                    }))
                }
            })
            .collect();
        batches.clear();
        runs
    }
}

impl RunPlanner<'_> {
    fn add(
        &mut self,
        batch: BatchId,
        of_batch: &PassBatch,
        piece: RunPiece,
    ) -> Result<(), VulkanDrawError> {
        let key = RunKey {
            route: self.dual_source.route(of_batch.mode, piece.coverage),
            source: piece.source,
        };
        let reads_destination = key.route.reads_destination();
        let joined = if reads_destination {
            self.reading_run_to_join(&key, batch, piece.drawn)?
        } else {
            self.joinable_run(&key, piece.drawn)?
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
            run.drawn = (run.drawn.into_iter().chain(piece.drawn)).reduce(PixelRect::union);
        }
        if let Some(drawn) = piece.drawn {
            self.drawn.add(drawn, at);
        }
        Ok(())
    }

    fn add_closed(&mut self, run: Box<GeometryRun>) -> Result<(), VulkanDrawError> {
        self.runs.push(PlannedRun::Closed(run));
        self.close_runs()
    }

    fn last_open_run_of(&self, key: &RunKey) -> Option<(usize, &OpenRun)> {
        let last = self.runs.len().checked_sub(1)?;
        match &self.runs[last] {
            PlannedRun::Open(run) if run.key == *key => Some((last, run)),
            PlannedRun::Open(_) | PlannedRun::Closed(_) => None,
        }
    }

    fn reading_run_to_join(
        &mut self,
        key: &RunKey,
        batch: BatchId,
        drawn: Option<PixelRect>,
    ) -> Result<Option<usize>, VulkanDrawError> {
        let Some(last) = (self.last_open_run_of(key))
            .filter(|(_, run)| run.batch == batch)
            .map(|(last, _)| last)
        else {
            return Ok(None);
        };
        let drawn_over = match drawn {
            Some(drawn) => self.last_run_over(drawn)? == Some(last),
            None => false,
        };
        Ok((!drawn_over).then_some(last))
    }

    fn joinable_run(
        &mut self,
        key: &RunKey,
        drawn: Option<PixelRect>,
    ) -> Result<Option<usize>, VulkanDrawError> {
        if let Some((last, _)) = self.last_open_run_of(key) {
            return Ok(Some(last));
        }
        let Some(&latest) = self.latest.get(key) else {
            return Ok(None);
        };
        let drawn_over_later = match drawn {
            Some(drawn) => self.last_run_over(drawn)? > Some(latest),
            None => false,
        };
        Ok((!drawn_over_later).then_some(latest))
    }

    fn last_run_over(&mut self, drawn: PixelRect) -> Result<Option<usize>, VulkanDrawError> {
        let finest_cell_side = match self.finest_cell_side {
            Some(side) => side,
            None => *(self.finest_cell_side)
                .insert(finest_cell_side(self.drawn_in_the_pass, self.extent)?),
        };
        (self.drawn).last_run_over(drawn, self.extent, finest_cell_side)
    }

    fn open(&mut self, key: RunKey, batch: BatchId) -> usize {
        let at = self.runs.len();
        let _earlier_run_of_the_key = self.latest.insert(key.clone(), at);
        self.runs.push(PlannedRun::Open(OpenRun {
            key,
            batch,
            pieces: Vec::new(),
            drawn: None,
        }));
        at
    }

    fn close_runs(&mut self) -> Result<(), VulkanDrawError> {
        self.latest.clear();
        self.drawn.clear()
    }
}

#[cfg(test)]
mod tests;
