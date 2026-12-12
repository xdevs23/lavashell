// SPDX-License-Identifier: GPL-3.0-only
use super::*;

#[test]
fn each_run_tightens_its_scissor_to_its_drawn_pieces_intersected_with_pass_scissor()
-> Result<(), RunTestFailure> {
    let extent = PixelExtent::new(1440, 3120)?;
    let pass_scissor = pixels(20..1420, 0..3120);
    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(
        batch,
        shape(0, ShaderFeatures::default(), [10, 0, 500, 413])?,
    );
    pass.add(
        batch,
        shape(1, ShaderFeatures::default(), [600, 40, 1440, 300])?,
    );
    pass.add(batch, glyph(2, 0, [100, 2714, 1340, 3078])?);

    let planned = planned_in(&mut pass, extent, &pass_scissor)?;
    let scissors: Vec<PixelRange> = planned.draw_runs().map(|run| run.scissor.clone()).collect();
    assert_eq!(
        scissors,
        [pixels(20..1420, 0..413), pixels(100..1340, 2714..3078)]
    );
    Ok(())
}

#[test]
fn fractional_bounds_expand_to_covered_pixels_and_disjoint_or_undrawn_runs_are_skipped()
-> Result<(), RunTestFailure> {
    let extent = PixelExtent::new(400, 400)?;
    let pass_scissor = pixels(15..300, 10..200);
    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(
        batch,
        RunPiece {
            coverage: Coverage::Shared,
            blend: PieceBlend::Batch,
            source: PieceSource::Brushed {
                mask: None,
                image: None,
            },
            drawn: DrawnQuads::One(PixelRect::from_edges(10.25, 20.5, 45.75, 60.125)?),
            range: RangeId::Frame,
            instances: 0..1,
            needs: ShaderFeatures::default(),
        },
    );
    pass.add(batch, glyph(1, 0, [310, 210, 390, 290])?);
    pass.add(batch, glyph_drawing_no_pixel(2, 1));

    let planned = planned_in(&mut pass, extent, &pass_scissor)?;
    let scissors: Vec<PixelRange> = planned.draw_runs().map(|run| run.scissor.clone()).collect();
    assert_eq!(scissors, [pixels(15..46, 20..61)]);
    assert_eq!(planned.order, [0]);
    Ok(())
}
