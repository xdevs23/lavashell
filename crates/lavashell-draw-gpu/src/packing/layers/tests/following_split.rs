// SPDX-License-Identifier: GPL-3.0-only
use super::{backdrop_steps, blur_box, pack_frame, sharp_rect};
use crate::error::{CountedValue, GpuDrawError};
use crate::frame_inputs::RootInputs;
use crate::instance_space::InstanceSpace;
use crate::packing::test_support::{
    NoExternalImages, NoPrograms, UnlimitedAtlasHost, mask_staging,
};
use crate::packing::{
    FrameData, FrameShading, PathTileCache, PieceRouting, SurfacePacking, WorkingSpace,
    premultiplied_in,
};
use crate::staged_bytes::staged_byte_range;
use crate::step_walker::{
    BlurDraw, CopyOutside, DrawInputs, PassLoad, RenderedPass, ScratchSlot, StepRecorder,
    StepWalker, WorkingImages,
};
use crate::steps::{DrawRun, GeometryRun, RootStart, Step};
use crate::workload::{DrawnShading, WorkloadTracker};
use lavashell_draw::{
    BlendMode, CornerRadii, FramePlanner, FrameSession, FramesInFlight, GlyphAtlas, LeafDraft,
    OutputColorSpace, Paint, PixelExtent, PixelRange, PixelRect, RetainedLeaf, RoundedRect,
    TimingLabel, WorkingColor,
};
use lavashell_draw_shaders::records::InstanceRecord;
use lavashell_draw_shaders::{BlurStep, DualSource, Partition, ShaderFeatures};
use lavashell_test_draw_gpu::StandInSampling;
use std::collections::HashSet;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WalkImage {
    Target(usize),
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WalkView {
    Image(WalkImage),
    Scratch(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WalkDraw {
    instances: Range<u32>,
    sampled_layer: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct WalkPass {
    load: PassLoad,
    written: PixelRange,
    draws: Vec<WalkDraw>,
}

#[derive(Default)]
struct WalkRecorder {
    passes: Vec<WalkPass>,
}

impl StepRecorder for WalkRecorder {
    type Sampling = StandInSampling;
    type Image = WalkImage;
    type View = WalkView;
    type Draw = WalkDraw;
    type Error = GpuDrawError;

    fn view_of(&self, image: WalkImage) -> WalkView {
        WalkView::Image(image)
    }

    fn ready_to_sample(&mut self, _view: &WalkView) -> Result<(), GpuDrawError> {
        Ok(())
    }

    fn copy_range(
        &mut self,
        _source: WalkImage,
        _destination: WalkImage,
        _range: &PixelRange,
        _outside: CopyOutside,
    ) -> Result<(), GpuDrawError> {
        Ok(())
    }

    fn scratch_view(&self, slot: ScratchSlot) -> Result<WalkView, GpuDrawError> {
        Ok(WalkView::Scratch(slot.index()))
    }

    fn blur_pass(
        &mut self,
        _step: BlurStep,
        _source: &WalkView,
        _slot: ScratchSlot,
        _draws: &[BlurDraw<'_>],
    ) -> Result<(), GpuDrawError> {
        Ok(())
    }

    fn prepare(
        &mut self,
        run: &DrawRun<StandInSampling>,
        inputs: DrawInputs<'_, WalkView>,
    ) -> Result<WalkDraw, GpuDrawError> {
        Ok(WalkDraw {
            instances: run.instances.clone(),
            sampled_layer: inputs.layer.is_some(),
        })
    }

    fn render(
        &mut self,
        _image: WalkImage,
        pass: RenderedPass<WalkDraw>,
    ) -> Result<(), GpuDrawError> {
        self.passes.push(WalkPass {
            load: pass.load,
            written: pass.written,
            draws: pass.draws,
        });
        Ok(())
    }
}

fn walk_passes(
    width: u32,
    height: u32,
    steps: &[Step<StandInSampling>],
) -> Result<Vec<WalkPass>, GpuDrawError> {
    let extent = PixelExtent::new(width, height)?;
    let images = WorkingImages {
        targets: vec![WalkImage::Target(0)],
        fade_views: Vec::new(),
        destination_copy: Some(WalkImage::Copy),
    };
    let mut walker = StepWalker::new(WalkRecorder::default(), images, extent);
    for step in steps {
        walker.record(step)?;
    }
    Ok(std::mem::take(&mut walker.recorder().passes))
}

fn pass_non_backdrop_colors(
    frame: &FrameData<StandInSampling>,
    pass: &WalkPass,
) -> Result<Vec<[f32; 4]>, GpuDrawError> {
    let mut space_bytes = vec![0_u8; frame.space_bytes()];
    let staged = frame.staged_bytes.as_bytes();
    for write in &frame.space_writes {
        let source = staged_byte_range(write.source_offset, write.size.get())?;
        let destination = staged_byte_range(write.destination_offset, write.size.get())?;
        space_bytes[destination].copy_from_slice(&staged[source]);
    }
    let mut colors = Vec::new();
    for draw in &pass.draws {
        if draw.sampled_layer {
            continue;
        }
        for order_at in draw.instances.clone() {
            let order_index = usize::try_from(order_at)
                .map_err(GpuDrawError::range(CountedValue::InstanceCount))?;
            let instance_id = usize::try_from(frame.instance_order[order_index])
                .map_err(GpuDrawError::range(CountedValue::InstanceCount))?;
            let start = instance_id * size_of::<InstanceRecord>();
            let end = start + size_of::<InstanceRecord>();
            let record: InstanceRecord = bytemuck::pod_read_unaligned(&space_bytes[start..end]);
            colors.push(record.color);
        }
    }
    Ok(colors)
}

fn pixels(columns: Range<u32>, rows: Range<u32>) -> PixelRange {
    PixelRange { columns, rows }
}

fn rounded_rect(
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    radius: f64,
) -> Result<RoundedRect, GpuDrawError> {
    Ok(RoundedRect::new(
        PixelRect::from_edges(left, top, right, bottom)?,
        CornerRadii::uniform(radius)?,
    ))
}

fn srgb(red: u8, green: u8, blue: u8) -> WorkingColor {
    WorkingColor::from_srgb_u8(red, green, blue, 255)
}

fn packed_color(color: WorkingColor) -> Result<[f32; 4], GpuDrawError> {
    premultiplied_in(color, WorkingSpace::LinearRec2020)
}

#[test]
fn disjoint_backdrops_keep_following_same_key_runs_disjoint_and_split_resumed_passes()
-> Result<(), GpuDrawError> {
    let header = pixels(0..1440, 0..413);
    let dock = pixels(42..1398, 2714..3078);
    let bg = Paint::solid(srgb(24, 30, 44));
    let fg = Paint::solid(srgb(230, 240, 255));
    let frame = pack_frame(1440, 3120, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        leaf.fill_rounded_rect(sharp_rect(40.0, 40.0, 200.0, 120.0)?, fg.clone());
        leaf.fill_rounded_rect(sharp_rect(100.0, 2760.0, 260.0, 2860.0)?, fg.clone());
        leaf.fill_rounded_rect(rounded_rect(300.0, 80.0, 500.0, 180.0, 16.0)?, fg.clone());
        leaf.fill_rounded_rect(
            rounded_rect(400.0, 2800.0, 600.0, 2920.0, 16.0)?,
            fg.clone(),
        );
        leaf.fill_rounded_rect(sharp_rect(600.0, 50.0, 800.0, 150.0)?, fg.clone());
        leaf.fill_rounded_rect(sharp_rect(700.0, 2780.0, 900.0, 2900.0)?, fg);
        Ok(())
    })?;

    let following: Vec<&PixelRange> = frame
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Backdrop {
                blurs, following, ..
            } => {
                assert_eq!(blurs.count(), 2);
                Some(following)
            }
            Step::Geometry { .. } | Step::Composite { .. } => None,
        })
        .flatten()
        .map(|run| match run {
            GeometryRun::Draw(draw) => &draw.scissor,
            GeometryRun::Program { runs, .. } => &runs[0].scissor,
        })
        .collect();
    assert!(following.len() >= 2);
    for scissor in &following {
        let in_header = scissor.rows.end <= header.rows.end;
        let in_dock = scissor.rows.start >= dock.rows.start;
        assert!(
            in_header ^ in_dock,
            "following run scissor {scissor:?} crossed disjoint backdrop regions"
        );
    }

    let passes = walk_passes(1440, 3120, &frame.steps)?;
    let resumed: Vec<&WalkPass> = passes
        .iter()
        .filter(|pass| pass.load == PassLoad::Keep)
        .collect();
    assert_eq!(resumed.len(), 2);
    assert_eq!(resumed[0].written, header);
    assert_eq!(resumed[1].written, dock);
    Ok(())
}

#[test]
fn spanning_following_draw_merges_disjoint_backdrops_and_preserves_order()
-> Result<(), GpuDrawError> {
    let bg = Paint::solid(srgb(24, 30, 44));
    let dock_before = srgb(200, 40, 40);
    let header_before = srgb(40, 200, 40);
    let spanning = srgb(40, 40, 220);
    let header_after = srgb(220, 200, 40);
    let frame = pack_frame(1440, 3120, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 2760.0, 260.0, 2860.0)?,
            Paint::solid(dock_before),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 40.0, 260.0, 120.0)?,
            Paint::solid(header_before),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 80.0, 260.0, 2820.0)?,
            Paint::solid(spanning),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 40.0, 260.0, 120.0)?,
            Paint::solid(header_after),
        );
        Ok(())
    })?;

    let passes = walk_passes(1440, 3120, &frame.steps)?;
    let resumed: Vec<&WalkPass> = passes
        .iter()
        .filter(|pass| pass.load == PassLoad::Keep)
        .collect();
    assert_eq!(resumed.len(), 1);
    assert_eq!(resumed[0].written, pixels(0..1440, 0..3078));

    let colors = pass_non_backdrop_colors(&frame, resumed[0])?;
    assert_eq!(
        colors,
        [
            packed_color(dock_before)?,
            packed_color(header_before)?,
            packed_color(spanning)?,
            packed_color(header_after)?,
        ]
    );
    Ok(())
}

#[test]
fn non_backdrop_and_overlapping_following_draws_preserve_order_without_bridging_backdrops()
-> Result<(), GpuDrawError> {
    let bg = Paint::solid(srgb(24, 30, 44));
    let below_header = srgb(200, 40, 40);
    let header_extension = srgb(40, 200, 40);
    let dock_draw = srgb(40, 40, 220);
    let middle_draw = srgb(220, 200, 40);
    let frame = pack_frame(1440, 3120, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 440.0, 200.0, 500.0)?,
            Paint::solid(below_header),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 380.0, 200.0, 460.0)?,
            Paint::solid(header_extension),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 2760.0, 200.0, 2860.0)?,
            Paint::solid(dock_draw),
        );
        leaf.fill_rounded_rect(
            sharp_rect(100.0, 1200.0, 200.0, 1300.0)?,
            Paint::solid(middle_draw),
        );
        Ok(())
    })?;

    let passes = walk_passes(1440, 3120, &frame.steps)?;
    let resumed: Vec<&WalkPass> = passes
        .iter()
        .filter(|pass| pass.load == PassLoad::Keep)
        .collect();
    assert_eq!(resumed.len(), 3);
    assert_eq!(resumed[0].written, pixels(0..1440, 0..500));
    assert_eq!(resumed[1].written, pixels(42..1398, 2714..3078));
    assert_eq!(resumed[2].written, pixels(100..200, 1200..1300));

    let header_colors = pass_non_backdrop_colors(&frame, resumed[0])?;
    assert_eq!(
        header_colors,
        [packed_color(below_header)?, packed_color(header_extension)?]
    );
    Ok(())
}

#[test]
fn destination_reading_following_draw_in_one_backdrop_keeps_other_backdrop_tight()
-> Result<(), GpuDrawError> {
    let header = pixels(0..1440, 0..413);
    let dock = pixels(42..1398, 2714..3078);
    let bg = Paint::solid(srgb(24, 30, 44));
    let fg = Paint::solid(srgb(220, 230, 240));
    let multiply = Paint::solid(srgb(160, 180, 200)).with_blend(BlendMode::Multiply);
    let frame = pack_frame(1440, 3120, true, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        leaf.fill_rounded_rect(sharp_rect(100.0, 20.0, 200.0, 80.0)?, fg.clone());
        leaf.fill_rounded_rect(sharp_rect(100.0, 2760.0, 200.0, 2860.0)?, fg.clone());
        leaf.fill_rounded_rect(sharp_rect(100.0, 40.0, 200.0, 120.0)?, multiply);
        leaf.fill_rounded_rect(sharp_rect(300.0, 2780.0, 400.0, 2880.0)?, fg);
        Ok(())
    })?;

    let passes = walk_passes(1440, 3120, &frame.steps)?;
    let resumed: Vec<&WalkPass> = passes
        .iter()
        .filter(|pass| pass.load == PassLoad::Keep)
        .collect();
    assert_eq!(resumed.len(), 3);
    assert_eq!(resumed[0].written, header);
    assert_eq!(resumed[1].written, pixels(100..200, 40..120));
    assert_eq!(resumed[2].written, dock);
    assert_eq!(resumed[2].draws.len(), 2);
    assert_eq!(resumed[2].draws[1].instances.len(), 2);
    Ok(())
}

fn pack_with_workload(
    width: u32,
    height: u32,
    record: impl FnOnce(&mut LeafDraft) -> Result<(), GpuDrawError>,
) -> Result<(FrameData<StandInSampling>, WorkloadTracker), GpuDrawError> {
    let extent = PixelExtent::new(width, height)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(extent);
    let mut drawn = Ok(());
    draft.draw(|leaf| drawn = record(leaf));
    drawn?;
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let host = UnlimitedAtlasHost {
        side: width.max(height),
        frames: FramesInFlight::default(),
    };
    let mut atlas = GlyphAtlas::new(&host);
    atlas.start_frame(&host);
    let mut space = InstanceSpace::new(());
    space.start_frame();
    let mut path_tiles = PathTileCache::default();
    let mut frame = FrameData::new(mask_staging()?);
    let mut workload = WorkloadTracker::default();
    let partition = Partition::specialized();
    frame.pack_in_space(
        &plan,
        FrameShading {
            dual_source: DualSource::Supported,
            programs: &NoPrograms,
            routing: PieceRouting {
                partition: &partition,
                workload: Some(&mut workload),
            },
        },
        RootInputs {
            external: &NoExternalImages,
            start: RootStart::Planned,
            output_headroom: OutputColorSpace::SrgbRgba8.headroom(),
        },
        SurfacePacking {
            atlas: &mut atlas,
            space: &mut space,
            path_tiles: &mut path_tiles,
        },
        FramesInFlight::default(),
        WorkingSpace::LinearRec2020,
    )?;
    Ok((frame, workload))
}

#[test]
fn disjoint_backdrop_following_matches_unsplit_workload_totals() -> Result<(), GpuDrawError> {
    let bg = Paint::solid(srgb(24, 30, 44));
    let fg = Paint::solid(srgb(230, 240, 255));
    let retained_card = rounded_rect(20.0, 20.0, 220.0, 140.0, 24.0)?;
    let retained = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(retained_card, fg.clone());
    })?;
    let inner_clip = sharp_rect(60.0, 60.0, 180.0, 100.0)?;
    let record_following = |leaf: &mut LeafDraft| -> Result<(), GpuDrawError> {
        leaf.fill_rounded_rect(sharp_rect(40.0, 40.0, 200.0, 120.0)?, fg.clone());
        leaf.fill_rounded_rect(sharp_rect(100.0, 2760.0, 260.0, 2860.0)?, fg.clone());
        leaf.fill_rounded_rect(rounded_rect(300.0, 80.0, 500.0, 180.0, 16.0)?, fg.clone());
        leaf.fill_rounded_rect(
            rounded_rect(400.0, 2800.0, 600.0, 2920.0, 16.0)?,
            fg.clone(),
        );
        leaf.clipped(inner_clip, |clipped| {
            clipped.place_retained(&retained);
        });
        Ok(())
    };

    let (split_frame, split_workload) = pack_with_workload(1440, 3120, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg.clone());
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        record_following(leaf)
    })?;
    let (unsplit_frame, unsplit_workload) = pack_with_workload(1440, 3120, |leaf| {
        leaf.fill_rounded_rect(sharp_rect(0.0, 0.0, 1440.0, 3120.0)?, bg);
        leaf.backdrop_blur(blur_box(sharp_rect(0.0, 0.0, 1440.0, 413.0)?, 24.0)?);
        leaf.backdrop_blur(blur_box(sharp_rect(42.0, 2714.0, 1398.0, 3078.0)?, 24.0)?);
        let mut timed_result = Ok(());
        leaf.timed(TimingLabel::numbered(7), |timed| {
            timed_result = record_following(timed);
        });
        timed_result
    })?;

    assert_ne!(backdrop_steps(&split_frame.steps), [(2, 0)]);
    assert_eq!(backdrop_steps(&unsplit_frame.steps), [(2, 0)]);

    let split_pixels: Vec<(ShaderFeatures, u64)> = split_workload.pixels().collect();
    let unsplit_pixels: Vec<(ShaderFeatures, u64)> = unsplit_workload.pixels().collect();
    assert_eq!(split_pixels, unsplit_pixels);

    let split_drawn: HashSet<DrawnShading> = split_workload.drawn().collect();
    let unsplit_drawn: HashSet<DrawnShading> = unsplit_workload.drawn().collect();
    assert_eq!(split_drawn, unsplit_drawn);
    Ok(())
}
