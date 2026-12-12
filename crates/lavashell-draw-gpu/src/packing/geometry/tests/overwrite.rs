// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::packing::WorkingSpace;
use crate::packing::test_support::{NoExternalImages, NoPrograms, SurfacePacker, mask_staging};
use crate::steps::{DrawRun, GeometryRun, PassStart, Shading, Step};
use lavashell_draw::{BlendMode, Group, OutputHeadroom, SweepDirection, WorkingColor};
use lavashell_draw_shaders::{BlendRoute, Brushing};

fn pack_geometry_step(
    extent: PixelExtent,
    root_start: RootStart,
    dual_source: DualSource,
    draw: impl FnOnce(&mut lavashell_draw::FrameDraft<'_>),
) -> Result<(Option<PassStart>, Vec<GeometryRun<StandInSampling>>), GpuDrawError> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    draw(&mut draft);
    let scene = draft.finish_borrowed();
    let plan = FramePlanner::default().plan(scene)?;
    let mut frame = FrameData::new(mask_staging()?);
    let atlas_host = crate::packing::test_support::UnlimitedAtlasHost {
        side: 512,
        frames: FramesInFlight::default(),
    };
    let mut atlas = GlyphAtlas::new(&atlas_host);
    atlas.start_frame(&atlas_host);
    let mut space = InstanceSpace::new(());
    space.start_frame();
    let mut path_tiles = PathTileCache::default();
    let partition = Partition::specialized();
    frame.pack_in_space(
        &plan,
        FrameShading {
            dual_source,
            programs: &NoPrograms,
            routing: PieceRouting {
                partition: &partition,
                workload: None,
            },
        },
        RootInputs {
            external: &NoExternalImages,
            output_headroom: OutputHeadroom::Bounded(PositiveScalar::ONE),
            start: root_start,
        },
        SurfacePacking {
            atlas: &mut atlas,
            space: &mut space,
            path_tiles: &mut path_tiles,
        },
        FramesInFlight::default(),
        WorkingSpace::LinearRec2020,
    )?;
    let geometry = frame
        .steps
        .iter()
        .find_map(|step| match step {
            Step::Geometry { start, runs, .. } => Some((start.clone(), runs.clone())),
            Step::Backdrop { .. } | Step::Composite { .. } => None,
        })
        .unwrap_or_default();
    Ok(geometry)
}

fn pack_with_root_start(
    extent: PixelExtent,
    root_start: RootStart,
    draw: impl FnOnce(&mut lavashell_draw::FrameDraft<'_>),
) -> Result<Vec<GeometryRun<StandInSampling>>, GpuDrawError> {
    Ok(pack_geometry_step(extent, root_start, DualSource::Supported, draw)?.1)
}

fn draw_run(run: &GeometryRun<StandInSampling>) -> Option<&DrawRun<StandInSampling>> {
    match run {
        GeometryRun::Draw(run) => Some(run),
        GeometryRun::Program { .. } => None,
    }
}

fn gradient_paint(
    kind: GradientKind,
    extend: GradientExtend,
    alpha: u8,
) -> Result<Paint, DrawError> {
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(30, 60, 120, alpha),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(180, 90, 60, 255),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        kind,
        stops,
        extend,
        InterpolationSpace::Srgb,
    )?)))
}

#[test]
fn opaque_full_cover_solid_and_ramp_backgrounds_route_as_overwrite() -> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(128, 96)?;
    let full = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 128.0, 96.0)?);
    let small = RoundedRect::sharp(PixelRect::from_edges(10.0, 10.0, 40.0, 40.0)?);
    let opaque = Paint::solid(WorkingColor::from_srgb_u8(40, 80, 160, 255));
    let foreground = Paint::solid(WorkingColor::from_srgb_u8(240, 200, 50, 255));

    let solid_runs = pack_with_root_start(extent, RootStart::Planned, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, opaque.clone());
            leaf.fill_rounded_rect(small, foreground.clone());
        });
    })?;
    assert_eq!(solid_runs.len(), 2);
    let first = draw_run(&solid_runs[0]);
    let second = draw_run(&solid_runs[1]);
    assert!(matches!(
        first,
        Some(run)
            if run.route == BlendRoute::Overwrite
                && matches!(run.shading, Shading::Built(Brushing::Shape, _))
                && run.scissor == extent.pixel_range()
    ));
    assert!(matches!(
        second,
        Some(run) if run.route == BlendRoute::SingleSource(BlendMode::SrcOver)
    ));

    let linear = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(128.0, 96.0)?,
        },
        GradientExtend::Clamp,
        255,
    )?;
    let ramp_runs = pack_with_root_start(extent, RootStart::Planned, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, linear);
            leaf.fill_rounded_rect(small, foreground.clone());
        });
    })?;
    assert_eq!(ramp_runs.len(), 2);
    assert!(matches!(
        draw_run(&ramp_runs[0]),
        Some(run)
            if run.route == BlendRoute::Overwrite
                && matches!(run.shading, Shading::Built(Brushing::Ramp, _))
    ));

    let sweep = gradient_paint(
        GradientKind::Sweep {
            center: VectorPoint::new(64.0, 48.0)?,
            start_angle: lavashell_draw::FiniteScalar::new(0.0)?,
            span: PositiveScalar::new(std::f64::consts::TAU)?,
            direction: SweepDirection::Clockwise,
        },
        GradientExtend::Repeat,
        255,
    )?;
    let sweep_runs = pack_with_root_start(extent, RootStart::Planned, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, sweep);
        });
    })?;
    assert_eq!(sweep_runs.len(), 1);
    assert!(matches!(
        draw_run(&sweep_runs[0]),
        Some(run)
            if run.route == BlendRoute::Overwrite
                && matches!(run.shading, Shading::Built(Brushing::Shape, _))
    ));

    let src_runs = pack_with_root_start(extent, RootStart::Planned, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(full, opaque.with_blend(BlendMode::Src));
        });
    })?;
    assert_eq!(src_runs.len(), 1);
    assert!(matches!(
        draw_run(&src_runs[0]),
        Some(run) if run.route == BlendRoute::Overwrite
    ));
    Ok(())
}

fn assert_no_overwrite(runs: &[GeometryRun<StandInSampling>], label: &str) {
    assert!(
        runs.iter()
            .filter_map(draw_run)
            .all(|run| run.route != BlendRoute::Overwrite),
        "{label} unexpectedly used BlendRoute::Overwrite"
    );
}

#[test]
fn translucent_decal_conical_and_faded_group_backgrounds_do_not_overwrite()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(128, 96)?;
    let full = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 128.0, 96.0)?);
    let opaque = Paint::solid(WorkingColor::from_srgb_u8(40, 80, 160, 255));
    let translucent = Paint::solid(WorkingColor::from_srgb_u8(40, 80, 160, 200));

    let decal = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(128.0, 96.0)?,
        },
        GradientExtend::Decal,
        255,
    )?;
    let translucent_grad = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(128.0, 96.0)?,
        },
        GradientExtend::Clamp,
        180,
    )?;
    let conical = gradient_paint(
        GradientKind::TwoPointConical {
            start_center: VectorPoint::new(32.0, 32.0)?,
            start_radius: lavashell_draw::NonNegativeScalar::new(4.0)?,
            end_center: VectorPoint::new(96.0, 64.0)?,
            end_radius: lavashell_draw::NonNegativeScalar::new(24.0)?,
        },
        GradientExtend::Clamp,
        255,
    )?;

    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(full, translucent));
        })?,
        "translucent solid",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(full, decal));
        })?,
        "decal gradient",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(full, translucent_grad));
        })?,
        "translucent gradient",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(full, conical));
        })?,
        "two-point conical gradient",
    );

    let mut packer = SurfacePacker::with_partition(512, Partition::specialized())?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let half_opacity = Group::with_opacity(UnitInterval::new(0.5)?);
    draft.draw(|leaf| {
        leaf.grouped(half_opacity, |group| {
            group.fill_rounded_rect(full, opaque);
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    packer.pack_plan(
        &plan,
        &NoExternalImages,
        OutputHeadroom::Bounded(PositiveScalar::ONE),
        false,
    )?;
    for step in &packer.frame.steps {
        if let Step::Geometry { runs, .. } = step {
            assert_no_overwrite(runs, "translucent group opacity");
        }
    }
    Ok(())
}

#[test]
fn clipped_partial_fractional_rounded_host_pixel_and_later_backgrounds_do_not_overwrite()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(128, 96)?;
    let full = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 128.0, 96.0)?);
    let partial = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 100.0, 96.0)?);
    let fractional = RoundedRect::sharp(PixelRect::from_edges(0.25, 0.0, 128.0, 96.0)?);
    let rounded_full = RoundedRect::new(full.rect, CornerRadii::uniform(4.0)?);
    let opaque = Paint::solid(WorkingColor::from_srgb_u8(40, 80, 160, 255));

    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| {
                leaf.clipped(full, |clipped| {
                    clipped.fill_rounded_rect(full, opaque.clone());
                });
            });
        })?,
        "clipped background",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(partial, opaque.clone()));
        })?,
        "partial rect",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(fractional, opaque.clone()));
        })?,
        "fractional edges",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(rounded_full, opaque.clone()));
        })?,
        "rounded rect",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::HostPixels, |draft| {
            draft.draw(|leaf| leaf.fill_rounded_rect(full, opaque.clone()));
        })?,
        "host pixels start",
    );
    assert_no_overwrite(
        &pack_with_root_start(extent, RootStart::Planned, |draft| {
            draft.draw(|leaf| {
                leaf.fill_rounded_rect(partial, opaque.clone());
                leaf.fill_rounded_rect(full, opaque);
            });
        })?,
        "second draw",
    );
    Ok(())
}

#[test]
fn opaque_ramp_rect_interiors_after_op_zero_route_as_overwrite_while_translucent_blends()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(256, 256)?;
    let background = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 256.0, 256.0)?);
    let opaque_card = RoundedRect::new(
        PixelRect::from_edges(16.0, 16.0, 140.0, 140.0)?,
        CornerRadii::uniform(16.0)?,
    );
    let translucent_card = RoundedRect::new(
        PixelRect::from_edges(120.0, 120.0, 240.0, 240.0)?,
        CornerRadii::uniform(16.0)?,
    );
    let opaque_ramp = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(16.0, 16.0)?,
            end: VectorPoint::new(140.0, 140.0)?,
        },
        GradientExtend::Clamp,
        255,
    )?;
    let translucent_ramp = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(120.0, 120.0)?,
            end: VectorPoint::new(240.0, 240.0)?,
        },
        GradientExtend::Clamp,
        220,
    )?;

    let runs = pack_with_root_start(extent, RootStart::Planned, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(
                background,
                Paint::solid(WorkingColor::from_srgb_u8(20, 24, 32, 255)),
            );
            leaf.fill_rounded_rect(opaque_card, opaque_ramp.clone());
            leaf.fill_rounded_rect(translucent_card, translucent_ramp);
        });
    })?;
    let ramp_routes: Vec<_> = runs
        .iter()
        .filter_map(draw_run)
        .filter_map(|run| match run.shading {
            Shading::Built(Brushing::Ramp, group) => Some((group, run.route)),
            Shading::Built(..) | Shading::Program(..) | Shading::External(..) => None,
        })
        .collect();
    assert!(
        ramp_routes.contains(&(MenuGroup::Rects.group(), BlendRoute::Overwrite)),
        "expected opaque Ramp+Rects interior to use Overwrite, got {ramp_routes:?}"
    );
    assert!(
        ramp_routes.contains(&(
            MenuGroup::Rects.group(),
            BlendRoute::SingleSource(BlendMode::SrcOver),
        )),
        "expected translucent Ramp+Rects interior to keep SingleSource(SrcOver), got {ramp_routes:?}"
    );
    assert!(
        ramp_routes.contains(&(
            MenuGroup::AxisRounded.group(),
            BlendRoute::SingleSource(BlendMode::SrcOver),
        )),
        "expected Ramp+AxisRounded rims to keep SingleSource(SrcOver), got {ramp_routes:?}"
    );
    Ok(())
}

#[test]
fn unreplaced_clear_keeps_pass_clear_for_overwrite_and_src_without_dual_source()
-> Result<(), GpuDrawError> {
    let extent = PixelExtent::new(256, 256)?;
    let opaque_ramp = gradient_paint(
        GradientKind::Linear {
            start: VectorPoint::new(0.0, 0.0)?,
            end: VectorPoint::new(256.0, 256.0)?,
        },
        GradientExtend::Clamp,
        255,
    )?;
    let full_corner_card = RoundedRect::new(
        PixelRect::from_edges(0.0, 0.0, 256.0, 256.0)?,
        CornerRadii::new(
            CornerRadius::circular(16.0)?,
            CornerRadius::ZERO,
            CornerRadius::ZERO,
            CornerRadius::ZERO,
        ),
    );
    let (corner_start, corner_runs) =
        pack_geometry_step(extent, RootStart::Planned, DualSource::Supported, |draft| {
            draft.draw(|leaf| {
                leaf.fill_rounded_rect(full_corner_card, opaque_ramp.clone());
            });
        })?;
    assert!(matches!(corner_start, Some(PassStart::Clear(_))));
    assert!(matches!(
        corner_runs.first().and_then(draw_run),
        Some(run) if run.route == BlendRoute::Overwrite && run.reads.is_none()
    ));

    let top_left = RoundedRect::sharp(PixelRect::from_edges(0.0, 0.0, 64.0, 64.0)?);
    let bottom_right = RoundedRect::sharp(PixelRect::from_edges(192.0, 192.0, 256.0, 256.0)?);
    let (src_start, src_runs) = pack_geometry_step(
        extent,
        RootStart::Planned,
        DualSource::Unsupported,
        |draft| {
            draft.draw(|leaf| {
                let src_opaque = opaque_ramp.with_blend(BlendMode::Src);
                leaf.fill_rounded_rect(top_left, src_opaque.clone());
                leaf.fill_rounded_rect(bottom_right, src_opaque);
            });
        },
    )?;
    assert!(matches!(src_start, Some(PassStart::Clear(_))));
    assert_eq!(src_runs.len(), 1);
    assert!(matches!(
        draw_run(&src_runs[0]),
        Some(run)
            if run.route == BlendRoute::Overwrite
                && run.reads.is_none()
                && run.scissor == extent.pixel_range()
    ));
    Ok(())
}
