// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::uploaded_images::{ImageKey, ImageLevels};
use crate::workload::DrawnShading;
use lavashell_draw::{ExternalImageId, ImageHandle, Program, ReadsCoverage, WorkingImage};
use lavashell_draw_shaders::{
    BlendRoute, Brushing, ExternalBrushing, MenuGroup, MenuGroups, ProgramBrushing,
};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum CoalesceTestFailure {
    #[error(transparent)]
    Run(#[from] RunTestFailure),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    IntegerRange(#[from] TryFromIntError),
    #[error("the process has used up its image ids")]
    ImageIdsUsedUp,
}

struct CoalesceProgram;

impl Program for CoalesceProgram {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

fn page(format: AtlasFormat, index: usize) -> AtlasPage {
    AtlasPage { format, index }
}

fn brushed_piece(
    id: u32,
    mask: Option<AtlasPage>,
    image: Option<ImageTexture<StandInSampling>>,
    needs: ShaderFeatures,
    [left, top, right, bottom]: [u32; 4],
) -> Result<RunPiece<StandInSampling>, DrawError> {
    let [left, top, right, bottom] = [left, top, right, bottom].map(f64::from);
    Ok(RunPiece {
        coverage: Coverage::Shared,
        source: PieceSource::Brushed { mask, image },
        drawn: DrawnQuads::One(PixelRect::from_edges(left, top, right, bottom)?),
        range: RangeId::Frame,
        instances: id..id + 1,
        needs,
    })
}

fn planned_specialized(
    pass: &mut PassPieces<StandInSampling>,
) -> Result<PlannedPass, RunTestFailure> {
    let partition = Partition::specialized();
    let mut routing = PieceRouting {
        partition: &partition,
        workload: None,
    };
    planned_by(pass, pass_extent()?, &mut routing)
}

#[test]
fn rects_axis_rounded_ramp_glyph_and_glyph_ramp_coalesce_into_one_axis_rounded_glyph_ramp_run()
-> Result<(), RunTestFailure> {
    let r8 = page(AtlasFormat::R8, 0);
    let ramp = page(AtlasFormat::Rgba16F, 0);
    let plain = ShaderFeatures::default();
    let axis = ShaderFeatures::new([ShaderFeature::AxisRounded]);

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(batch, brushed_piece(0, None, None, plain, [0, 0, 100, 80])?);
    pass.add(batch, brushed_piece(1, None, None, axis, [0, 0, 100, 80])?);
    pass.add(
        batch,
        brushed_piece(
            2,
            None,
            Some(ImageTexture::Atlas(ramp)),
            axis,
            [10, 10, 90, 70],
        )?,
    );
    pass.add(
        batch,
        brushed_piece(3, Some(r8), None, plain, [16, 20, 80, 36])?,
    );
    pass.add(
        batch,
        brushed_piece(
            4,
            Some(r8),
            Some(ImageTexture::Atlas(ramp)),
            plain,
            [16, 40, 80, 56],
        )?,
    );

    let planned = planned_specialized(&mut pass)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0, 1, 2, 3, 4]]));
    let runs: Vec<_> = planned.draw_runs().collect();
    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].shading,
        Shading::Built(Brushing::GlyphRamp, MenuGroup::AxisRounded.group())
    );
    assert_eq!(runs[0].mask, Some(r8));
    assert_eq!(runs[0].image, Some(ImageTexture::Atlas(ramp)));
    Ok(())
}

#[test]
fn different_mask_atlas_pages_never_coalesce_into_one_run() -> Result<(), RunTestFailure> {
    let r8 = page(AtlasFormat::R8, 0);
    let r16f = page(AtlasFormat::R16F, 0);
    let r8_second = page(AtlasFormat::R8, 1);
    let plain = ShaderFeatures::default();

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(
        batch,
        brushed_piece(0, Some(r8), None, plain, [0, 0, 20, 20])?,
    );
    pass.add(
        batch,
        brushed_piece(1, Some(r16f), None, plain, [30, 0, 50, 20])?,
    );
    pass.add(
        batch,
        brushed_piece(2, Some(r8_second), None, plain, [60, 0, 80, 20])?,
    );
    pass.add(
        batch,
        brushed_piece(3, Some(r8), None, plain, [90, 0, 110, 20])?,
    );

    let planned = planned_specialized(&mut pass)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0, 3], &[1], &[2]]));
    let masks: Vec<_> = planned.draw_runs().map(|run| run.mask).collect();
    assert_eq!(masks, [Some(r8), Some(r16f), Some(r8_second)]);
    Ok(())
}

#[test]
fn analytical_gradient_never_coalesces_with_ramp_under_specialized_or_full_partition()
-> Result<(), RunTestFailure> {
    let ramp = page(AtlasFormat::Rgba16F, 0);
    let plain = ShaderFeatures::default();
    let gradient = ShaderFeatures::new([ShaderFeature::Gradient]);

    for use_full in [false, true] {
        let mut grad_first = PassPieces::default();
        let batch = grad_first.start_batch(BlendMode::SrcOver, None);
        grad_first.add(
            batch,
            brushed_piece(0, None, None, gradient, [0, 0, 40, 40])?,
        );
        grad_first.add(
            batch,
            brushed_piece(
                1,
                None,
                Some(ImageTexture::Atlas(ramp)),
                plain,
                [50, 0, 90, 40],
            )?,
        );
        let planned_first = if use_full {
            planned(&mut grad_first, pass_extent()?)?
        } else {
            planned_specialized(&mut grad_first)?
        };
        assert_eq!(planned_first.drawn()?, pieces(&[&[0], &[1]]));

        let mut ramp_first = PassPieces::default();
        let batch = ramp_first.start_batch(BlendMode::SrcOver, None);
        ramp_first.add(
            batch,
            brushed_piece(
                0,
                None,
                Some(ImageTexture::Atlas(ramp)),
                plain,
                [0, 0, 40, 40],
            )?,
        );
        ramp_first.add(
            batch,
            brushed_piece(1, None, None, gradient, [50, 0, 90, 40])?,
        );
        let planned_second = if use_full {
            planned(&mut ramp_first, pass_extent()?)?
        } else {
            planned_specialized(&mut ramp_first)?
        };
        assert_eq!(planned_second.drawn()?, pieces(&[&[0], &[1]]));
    }
    Ok(())
}

#[test]
fn uploaded_images_external_images_and_programs_never_coalesce_into_glyph_ramp()
-> Result<(), CoalesceTestFailure> {
    let r8 = page(AtlasFormat::R8, 0);
    let ramp = page(AtlasFormat::Rgba16F, 0);
    let plain = ShaderFeatures::default();
    let pixels = WorkingImage::transparent(PixelExtent::new(1, 1)?);
    let handle = ImageHandle::new(Arc::new(pixels)).ok_or(CoalesceTestFailure::ImageIdsUsedUp)?;
    let uploaded = ImageTexture::Uploaded(ImageKey {
        id: handle.id(),
        levels: ImageLevels::Base,
    });
    let external = ImageTexture::External {
        image: ExternalImageId::unique(),
        sampling: StandInSampling::Decoded,
    };

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(
        batch,
        brushed_piece(
            0,
            Some(r8),
            Some(ImageTexture::Atlas(ramp)),
            plain,
            [0, 0, 20, 20],
        )?,
    );
    pass.add(
        batch,
        brushed_piece(1, None, Some(uploaded.clone()), plain, [30, 0, 50, 20])?,
    );
    pass.add(
        batch,
        brushed_piece(2, None, Some(external.clone()), plain, [60, 0, 80, 20])?,
    );
    pass.add(
        batch,
        RunPiece {
            coverage: Coverage::Shared,
            source: PieceSource::Program(ProgramId::of::<CoalesceProgram>()),
            drawn: DrawnQuads::One(PixelRect::from_edges(90.0, 0.0, 110.0, 20.0)?),
            range: RangeId::Frame,
            instances: 3..4,
            needs: plain,
        },
    );
    pass.add(
        batch,
        brushed_piece(4, None, None, plain, [120, 0, 140, 20])?,
    );

    let planned = planned_specialized(&mut pass)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0, 4], &[1], &[2], &[3]]));
    let shadings: Vec<_> = planned.draw_runs().map(|run| run.shading).collect();
    assert_eq!(
        shadings,
        [
            Shading::Built(Brushing::GlyphRamp, MenuGroup::Rects.group()),
            Shading::Built(Brushing::Image, MenuGroup::Rects.group()),
            Shading::External(ExternalBrushing::Image, StandInSampling::Decoded),
            Shading::Program(ProgramId::of::<CoalesceProgram>(), ProgramBrushing::Covered),
        ]
    );
    Ok(())
}

#[test]
fn overlapping_intervening_incompatible_runs_preserve_exact_painters_order()
-> Result<(), RunTestFailure> {
    let r8 = page(AtlasFormat::R8, 0);
    let r16f = page(AtlasFormat::R16F, 0);
    let plain = ShaderFeatures::default();
    let paths = ShaderFeatures::new([ShaderFeature::Paths]);

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(
        batch,
        brushed_piece(0, Some(r8), None, plain, [0, 0, 80, 80])?,
    );
    pass.add(
        batch,
        brushed_piece(1, Some(r16f), None, plain, [20, 20, 60, 60])?,
    );
    pass.add(
        batch,
        brushed_piece(2, Some(r8), None, plain, [30, 30, 70, 70])?,
    );
    pass.add(
        batch,
        brushed_piece(3, None, None, paths, [40, 40, 90, 90])?,
    );
    pass.add(
        batch,
        brushed_piece(4, None, None, plain, [50, 50, 85, 85])?,
    );
    pass.add(
        batch,
        brushed_piece(5, None, None, plain, [200, 0, 240, 40])?,
    );

    let planned = planned_specialized(&mut pass)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0, 5], &[1], &[2], &[3], &[4]]));
    let groups: Vec<_> = planned.draw_runs().map(|run| run.shading).collect();
    assert_eq!(
        groups,
        [
            Shading::Built(Brushing::Glyph, MenuGroup::Rects.group()),
            Shading::Built(Brushing::Glyph, MenuGroup::Rects.group()),
            Shading::Built(Brushing::Glyph, MenuGroup::Rects.group()),
            Shading::Built(Brushing::Shape, MenuGroup::Paths.group()),
            Shading::Built(Brushing::Shape, MenuGroup::Rects.group()),
        ]
    );
    Ok(())
}

#[test]
fn partition_without_axis_rounded_refuses_to_promote_rects_into_full() -> Result<(), RunTestFailure>
{
    let plain = ShaderFeatures::default();
    let axis = ShaderFeatures::new([ShaderFeature::AxisRounded]);
    let partition = Partition::of(
        MenuGroups::new([MenuGroup::Rects, MenuGroup::Full]),
        |_menu, _needs| Some(0),
    );
    assert_eq!(partition.group_of(plain), MenuGroup::Rects.group());
    assert_eq!(partition.group_of(axis), MenuGroup::Full.group());

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(batch, brushed_piece(0, None, None, plain, [0, 0, 40, 40])?);
    pass.add(batch, brushed_piece(1, None, None, axis, [50, 0, 90, 40])?);

    let mut routing = PieceRouting {
        partition: &partition,
        workload: None,
    };
    let planned = planned_by(&mut pass, pass_extent()?, &mut routing)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0], &[1]]));
    let shadings: Vec<_> = planned.draw_runs().map(|run| run.shading).collect();
    assert_eq!(
        shadings,
        [
            Shading::Built(Brushing::Shape, MenuGroup::Rects.group()),
            Shading::Built(Brushing::Shape, MenuGroup::Full.group()),
        ]
    );
    Ok(())
}

#[test]
fn workload_records_finalized_coalesced_glyph_ramp_and_omits_eliminated_axis_switches()
-> Result<(), RunTestFailure> {
    let r8 = page(AtlasFormat::R8, 0);
    let ramp = page(AtlasFormat::Rgba16F, 0);
    let plain = ShaderFeatures::default();
    let axis = ShaderFeatures::new([ShaderFeature::AxisRounded]);
    let edges = ShaderFeatures::new([ShaderFeature::Edges]);

    let mut pass = PassPieces::default();
    let batch = pass.start_batch(BlendMode::SrcOver, None);
    pass.add(batch, brushed_piece(0, None, None, plain, [0, 0, 20, 10])?);
    pass.add(batch, brushed_piece(1, None, None, axis, [20, 0, 30, 10])?);
    pass.add(
        batch,
        brushed_piece(
            2,
            None,
            Some(ImageTexture::Atlas(ramp)),
            plain,
            [30, 0, 40, 10],
        )?,
    );
    pass.add(
        batch,
        brushed_piece(3, Some(r8), None, plain, [40, 0, 50, 10])?,
    );
    pass.add(batch, brushed_piece(4, None, None, edges, [60, 0, 70, 10])?);

    let partition = Partition::specialized();
    let mut workload = WorkloadTracker::default();
    let mut routing = PieceRouting {
        partition: &partition,
        workload: Some(&mut workload),
    };
    let planned = planned_by(&mut pass, pass_extent()?, &mut routing)?;
    assert_eq!(planned.drawn()?, pieces(&[&[0, 1, 2, 3], &[4]]));

    let drawn: Vec<_> = workload.drawn().collect();
    assert!(drawn.contains(&DrawnShading {
        brushing: Brushing::GlyphRamp,
        route: BlendRoute::SingleSource(BlendMode::SrcOver),
        needs: axis,
    }));
    assert_eq!(
        workload.pixels().collect::<Vec<_>>(),
        [(axis, 500), (edges, 100)]
    );
    assert_eq!(workload.adjacent().collect::<Vec<_>>(), [(plain, edges, 1)]);
    Ok(())
}
