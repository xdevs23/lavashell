// SPDX-License-Identifier: GPL-3.0-only
use super::{ReferenceTestFailure, rect};
use crate::WriteCounts;
use lavashell_draw::{
    FramePlanner, FrameSession, GlyphFaceId, GlyphMaskKey, GlyphMaskKind, GlyphMasks,
    GlyphPositioning, GlyphRun, Paint, PathData, PixelExtent, PositionedGlyph, PositiveScalar,
    RunGlyph, VectorPoint, WorkingColor,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use std::sync::Arc;

struct InkOnly;

impl GlyphMasks for InkOnly {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }
}

#[test]
fn write_counts_add_one_write_per_glyph_of_a_run_over_the_pixels_each_glyph_reaches()
-> Result<(), ReferenceTestFailure> {
    let face = GlyphFaceId::next().ok_or(ReferenceTestFailure::MissingFixture("face id"))?;
    let glyphs = [2.0, 6.0]
        .into_iter()
        .map(|left| {
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph: 1,
                    size: PositiveScalar::new(8.0)?,
                },
                origin: VectorPoint::new(left, 8.0)?,
                ink: rect(left, 2.0, left + 8.0, 8.0)?,
            })
        })
        .collect::<Result<Vec<_>, ReferenceTestFailure>>()?;
    let run = GlyphRun::new(
        glyphs,
        GlyphPositioning::QuarterPixel,
        GlyphMaskKind::Grayscale,
        Arc::new(InkOnly),
    )?
    .ok_or(ReferenceTestFailure::MissingFixture("glyph run"))?;
    let extent = PixelExtent::new(20, 10)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draft.draw(|leaf| {
        leaf.draw_glyphs(
            Arc::new(run),
            Paint::solid(WorkingColor::from_srgb_u8(200, 40, 40, 128)),
        );
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let counts = WriteCounts::of(&plan)?;
    assert_eq!(
        [
            counts.at(3, 5),
            counts.at(8, 5),
            counts.at(12, 5),
            counts.at(17, 5)
        ],
        [2, 3, 2, 1]
    );
    Ok(())
}
