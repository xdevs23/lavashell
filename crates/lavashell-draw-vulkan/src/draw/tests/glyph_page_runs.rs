// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawBackend;
use crate::steps::{GeometryRun, Step};
use crate::test_device::{DeviceTestFailure, create_render_target, open_test_device};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, DrawError, FramePlanner, FrameSession, GlyphFaceId, GlyphMask, GlyphMaskKey,
    GlyphMaskKind, GlyphMaskPixels, GlyphMasks, GlyphPositioning, GlyphRun, Paint, PathData,
    PixelExtent, PixelRect, PositionedGlyph, PositiveScalar, ProgramLayer, ReadbackRequest,
    RunGlyph, VectorPoint, WorkingColor,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_vulkan::PipelineCache;
use std::collections::BTreeSet;
use std::sync::Arc;

const MASK_SIDE: u32 = 200;
const COLUMNS: u32 = 4;
const GLYPHS: u32 = 12;

struct SquareMasks;

impl GlyphMasks for SquareMasks {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }

    fn rasterize(&self, _: &GlyphMaskKey) -> Result<Option<GlyphMask>, ErasedFailure> {
        let extent = PixelExtent::new(MASK_SIDE, MASK_SIDE).map_err(ErasedFailure::of)?;
        let levels = vec![255; extent.pixel_count()];
        GlyphMask::new(0, 0, extent, GlyphMaskPixels::R8(levels))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn run_of(face: GlyphFaceId, glyphs: &[u32]) -> Result<Option<GlyphRun>, DrawError> {
    let side = f64::from(MASK_SIDE);
    let positioned = (glyphs.iter().zip(0_u32..))
        .map(|(&glyph, cell)| {
            let left = f64::from(cell % COLUMNS) * side;
            let top = f64::from(cell / COLUMNS) * side;
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph,
                    size: PositiveScalar::new(side)?,
                },
                origin: VectorPoint::new(left, top)?,
                ink: PixelRect::from_edges(left, top, left + side, top + side)?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    GlyphRun::new(
        positioned,
        GlyphPositioning::WholePixel,
        GlyphMaskKind::Grayscale,
        Arc::new(SquareMasks),
    )
}

#[test]
fn resident_glyphs_on_three_pages_drawn_in_turn_without_sharing_a_pixel_take_one_run_per_page()
-> Result<(), DeviceTestFailure> {
    let extent = PixelExtent::new(COLUMNS * MASK_SIDE, GLYPHS / COLUMNS * MASK_SIDE)?;
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let mut backend = VulkanDrawBackend::new(&cache, &ProgramLayer::default())?;
    let mut target = create_render_target(
        &device,
        vk::Extent2D {
            width: extent.width(),
            height: extent.height(),
        },
    )?;
    let face = GlyphFaceId::next().ok_or(DeviceTestFailure::FaceIdsUsedUp)?;
    let placed_in_turn: Vec<u32> = (0..GLYPHS).collect();
    let pages_in_turn: Vec<u32> = (0..COLUMNS)
        .flat_map(|column| (0..GLYPHS / COLUMNS).map(move |row| row * COLUMNS + column))
        .collect();
    let mut session = FrameSession::default();
    for glyphs in [placed_in_turn, pages_in_turn] {
        let run = run_of(face, &glyphs)?.ok_or(DeviceTestFailure::Missing("glyph run"))?;
        let mut draft = session.begin(extent);
        draft.draw(|leaf| {
            leaf.draw_glyphs(
                Arc::new(run),
                Paint::solid(WorkingColor::from_srgb_u8(240, 240, 240, 255)),
            );
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let _drawn = backend.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    }
    let glyph_runs: Vec<_> = (backend.resources.frame.steps.iter())
        .flat_map(|step| match step {
            Step::Geometry { runs, .. } => runs.as_slice(),
            Step::Backdrop { .. } | Step::Composite { .. } => &[],
        })
        .filter_map(|run| match run {
            GeometryRun::Draw(run) => run.mask,
            GeometryRun::Program { .. } => None,
        })
        .collect();
    let pages: BTreeSet<usize> = glyph_runs.iter().map(|page| page.index).collect();
    assert!(pages.len() >= 3, "{glyph_runs:?}");
    assert_eq!(glyph_runs.len(), pages.len(), "{glyph_runs:?}");
    Ok(())
}
