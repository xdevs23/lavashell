// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::steps::Shading;
use lavashell_draw::{
    FiniteScalar, Group, HuePath, NonNegativeScalar, RampMaskSpec, SweepDirection,
};
use lavashell_draw_shaders::shader_codes::{BrushKind, ShaderCode};
use lavashell_draw_shaders::{Brushing, ShaderFeature};
use lavashell_enum_values::FlagSet;

fn build_oklch_mixed_srgb_plan(
    session: &mut FrameSession,
) -> Result<lavashell_draw::ExecutionPlan, GpuDrawError> {
    let purple = WorkingColor::from_srgb_u8(0xA8, 0x55, 0xF7, 255);
    let sky = WorkingColor::from_srgb_u8(0x38, 0xBD, 0xF8, 255);
    let indigo = WorkingColor::from_srgb_u8(0x63, 0x66, 0xF1, 255);
    let two_stop = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, purple),
        vec![GradientStop::new(UnitInterval::ONE, sky)],
    )?;
    let three_stop = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, sky),
        vec![
            GradientStop::new(UnitInterval::new(0.5)?, indigo),
            GradientStop::new(UnitInterval::ONE, purple),
        ],
    )?;
    let hard_mid = UnitInterval::new(0.5)?;
    let hard_stops = GradientStops::new(
        GradientStop::new(UnitInterval::ZERO, purple),
        vec![
            GradientStop::new(hard_mid, purple),
            GradientStop::new(hard_mid, sky),
            GradientStop::new(UnitInterval::ONE, sky),
        ],
    )?;

    let paints = [
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 0.0)?,
                end: VectorPoint::new(128.0, 0.0)?,
            },
            two_stop.clone(),
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 32.0)?,
                end: VectorPoint::new(128.0, 32.0)?,
            },
            three_stop,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Sweep {
                center: VectorPoint::new(32.0, 96.0)?,
                start_angle: FiniteScalar::new(0.0)?,
                span: PositiveScalar::new(std::f64::consts::TAU)?,
                direction: SweepDirection::Clockwise,
            },
            two_stop.clone(),
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::TwoPointConical {
                start_center: VectorPoint::new(96.0, 96.0)?,
                start_radius: NonNegativeScalar::ZERO,
                end_center: VectorPoint::new(112.0, 96.0)?,
                end_radius: NonNegativeScalar::new(24.0)?,
            },
            two_stop,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
        Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 128.0)?,
                end: VectorPoint::new(128.0, 128.0)?,
            },
            hard_stops,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)),
    ];
    let slots = [
        RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 128.0, 32.0)?),
        RoundedRect::sharp(PixelRect::from_edges(0.0, 32.0, 128.0, 64.0)?),
        RoundedRect::sharp(PixelRect::from_edges(0.0, 64.0, 64.0, 128.0)?),
        RoundedRect::sharp(PixelRect::from_edges(64.0, 64.0, 128.0, 128.0)?),
        RoundedRect::sharp(PixelRect::from_edges(0.0, 128.0, 128.0, 192.0)?),
    ];
    let mut draft = session.begin(PixelExtent::new(128, 192)?);
    draft.clear(WorkingColor::from_srgb_u8(12, 16, 24, 255));
    draft.draw(|leaf| {
        for (slot, paint) in slots.into_iter().zip(paints) {
            leaf.fill_rounded_rect(slot, paint);
        }
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

#[test]
fn oklch_srgb_gamut_excursion_ramps_and_non_ramp_srgb_gradients_stay_in_linear_srgb()
-> Result<(), GpuDrawError> {
    let mut session = FrameSession::default();
    let plan = build_oklch_mixed_srgb_plan(&mut session)?;
    let host = UnlimitedAtlasHost {
        side: 512,
        frames: FramesInFlight::default(),
    };
    let mut atlas = GlyphAtlas::new(&host);
    let mut space = InstanceSpace::new(());
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    let partition = Partition::specialized();

    atlas.start_frame(&host);
    space.start_frame();
    assert_eq!(
        frame.prepare_working_space(
            &plan,
            OutputColorSpace::SrgbRgba8EncodedOnWrite,
            RootStart::Planned,
            &atlas,
        )?,
        WorkingSpace::LinearSrgb
    );
    assert!(frame.try_place_prepared_ramps(&mut atlas));
    frame.pack_in_space(
        &plan,
        FrameShading {
            dual_source: DualSource::Supported,
            programs: &NoPrograms,
            routing: PieceRouting {
                partition: &partition,
                workload: None,
            },
        },
        RootInputs {
            external: &NoExternalImages,
            start: RootStart::Planned,
            output_headroom: OutputHeadroom::Bounded(PositiveScalar::ONE),
        },
        SurfacePacking {
            atlas: &mut atlas,
            space: &mut space,
            path_tiles: &mut path_tiles,
        },
        FramesInFlight::default(),
        WorkingSpace::LinearSrgb,
    )?;

    assert_eq!(frame.mask_uploads.len(), 2);
    for upload in &frame.mask_uploads {
        assert_eq!(upload.slot.format, AtlasFormat::Rgba8Srgb);
    }

    let mut ramp_instances = 0_usize;
    let mut gradient_instances = 0_usize;
    for step in &frame.steps {
        for run in step.runs() {
            let Shading::Built(brushing, group) = run.shading else {
                continue;
            };
            let start = usize::try_from(run.instances.start)
                .ok()
                .ok_or(DrawError::GeometryOverflow)?;
            let end = usize::try_from(run.instances.end)
                .ok()
                .ok_or(DrawError::GeometryOverflow)?;
            for instance in &frame.range.instances[start..end] {
                if instance.paint[0] == BrushKind::Gradient.code() {
                    assert!(group.features().contains(ShaderFeature::Gradient));
                    gradient_instances += 1;
                } else {
                    assert_eq!(instance.paint[0], BrushKind::Ramp.code());
                    assert_eq!(brushing, Brushing::Ramp);
                    assert!(!group.features().contains(ShaderFeature::Gradient));
                    ramp_instances += 1;
                }
            }
        }
    }
    assert_eq!(ramp_instances, 2);
    assert_eq!(gradient_instances, 3);
    Ok(())
}

#[test]
fn translucent_excursion_and_grouped_out_of_gamut_oklch_fall_back_to_rec2020()
-> Result<(), GpuDrawError> {
    let host = UnlimitedAtlasHost {
        side: 512,
        frames: FramesInFlight::default(),
    };
    let mut atlas = GlyphAtlas::new(&host);
    atlas.start_frame(&host);
    let mut frame = FrameData::<StandInSampling>::new(mask_staging()?);
    let rect = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 64.0, 64.0)?);

    let translucent_excursion_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(0xA8, 0x55, 0xF7, 200),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(0x38, 0xBD, 0xF8, 200),
        )],
    )?;
    let negative_red_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(0, 255, 0, 200),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(0, 0, 255, 200),
        )],
    )?;
    let opaque_excursion_stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(0xA8, 0x55, 0xF7, 255),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(0x38, 0xBD, 0xF8, 255),
        )],
    )?;

    let clamped_spec = RampMaskSpec::of_encoding(
        &opaque_excursion_stops,
        InterpolationSpace::Oklch(HuePath::Shorter),
        RampEncoding::SrgbRgba8OpaqueClamped,
    )
    .ok_or(DrawError::GeometryOverflow)?;
    let clamped_mask = clamped_spec
        .rasterize()?
        .ok_or(DrawError::GeometryOverflow)?;
    assert!(
        atlas
            .try_place_optional(clamped_spec.key(), &clamped_mask)
            .is_some()
    );
    let strict_key = RampMaskKey::of_encoding(
        &opaque_excursion_stops,
        InterpolationSpace::Oklch(HuePath::Shorter),
        RampEncoding::SrgbRgba8,
    )
    .ok_or(DrawError::GeometryOverflow)?;
    assert!(!atlas.contains_mask(&AtlasMaskKey::Ramp(strict_key)));

    let make_paint = |stops| -> Result<Paint, DrawError> {
        Ok(Paint::gradient(Arc::new(GradientSpec::new(
            GradientKind::Linear {
                start: VectorPoint::new(0.0, 0.0)?,
                end: VectorPoint::new(64.0, 0.0)?,
            },
            stops,
            GradientExtend::Clamp,
            InterpolationSpace::Oklch(HuePath::Shorter),
        )?)))
    };

    let mut session = FrameSession::default();
    let half = UnitInterval::new(0.5)?;
    for (paint, is_grouped_case) in [
        (make_paint(translucent_excursion_stops)?, false),
        (make_paint(negative_red_stops)?, false),
        (make_paint(opaque_excursion_stops)?, true),
    ] {
        let mut draft = session.begin(PixelExtent::new(64, 64)?);
        draft.draw(|leaf| {
            if is_grouped_case {
                leaf.grouped(Group::with_opacity(half), |inside| {
                    inside.fill_rounded_rect(rect, paint);
                });
            } else {
                leaf.fill_rounded_rect(rect, paint);
            }
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        assert_eq!(
            frame.prepare_working_space(
                &plan,
                OutputColorSpace::SrgbRgba8EncodedOnWrite,
                RootStart::Planned,
                &atlas,
            )?,
            WorkingSpace::LinearRec2020
        );
    }
    Ok(())
}
