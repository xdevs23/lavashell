// SPDX-License-Identifier: GPL-3.0-only
use super::geometry::instance_quads;
use crate::VulkanDrawBackend;
use crate::lavapipe::{LavapipeTestFailure, create_render_target, open_lavapipe_device};
use crate::records::{
    CountedRecordHeader, InstanceRecord, OutlinePieceRecord, ShadowRecord, Words,
};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, ConvexOutline, CornerRadii, DrawError, ExecutionPlan, FrameMetrics,
    FramePlanner, FrameSession, Paint, PassKind, PixelExtent, PixelRect, PositiveScalar,
    PrimitiveShape, ReadbackRequest, RoundedRect, RoundedShadow, ShadowInterior, ShapeId,
    SubmissionTimes, WorkingColor,
};
use lavashell_vulkan::PipelineCache;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const WARM_UP_FRAMES: usize = 20;
const MEASURED_FRAMES: usize = 200;
const CARDS: u32 = 50;

fn uploaded_bytes_of(plan: &ExecutionPlan) -> usize {
    let (shapes, extent) = (plan.shapes(), plan.extent());
    let mut outlined = HashSet::new();
    let mut outline = |id: ShapeId| {
        let pieces = ConvexOutline::of(shapes.shape(id)).pieces().len();
        let first_use = outlined.insert(id);
        usize::from(first_use)
            * (size_of::<CountedRecordHeader>() + pieces * size_of::<OutlinePieceRecord>())
    };
    (plan.passes().iter())
        .filter_map(|pass| match pass {
            PassKind::Geometry(geometry) => Some(geometry),
            PassKind::BackdropBlur(_) | PassKind::CompositeTarget(_) => None,
        })
        .flat_map(|geometry| {
            (plan.batches_of(geometry).iter())
                .flat_map(|batch| plan.ops_of(batch))
                .map(|op| (op, geometry.scissor()))
        })
        .map(|(op, scissor)| {
            let quads = instance_quads(op, shapes, scissor, extent);
            let shape = match op.shape() {
                _ if quads.is_empty() => 0,
                PrimitiveShape::RoundedRect(shape) => outline(*shape),
                PrimitiveShape::Band { outer, inner } => outline(*outer) + outline(*inner),
                PrimitiveShape::Shadow { caster, .. } => {
                    outline(*caster) + size_of::<ShadowRecord>()
                }
                PrimitiveShape::Path(path) => {
                    size_of::<CountedRecordHeader>() + path.segments().len() * size_of::<Words>()
                }
            };
            quads.len() * size_of::<InstanceRecord>() + shape
        })
        .sum()
}

fn plan_50_card_frame(
    extent: PixelExtent,
    session: &mut FrameSession,
    planner: &mut FramePlanner,
    plan: &mut ExecutionPlan,
) -> Result<(), DrawError> {
    let (radii, inner_radii) = (CornerRadii::uniform(12.0)?, CornerRadii::uniform(10.0)?);
    let mut cards = Vec::new();
    for index in 0..CARDS {
        let x = 24.0 + f64::from(index % 10) * 124.0;
        let y = 24.0 + f64::from(index / 10) * 136.0;
        let card = RoundedRect::new(PixelRect::from_origin_size(x, y, 112.0, 120.0)?, radii);
        let inner = RoundedRect::new(
            PixelRect::from_origin_size(x + 2.0, y + 2.0, 108.0, 116.0)?,
            inner_radii,
        );
        let shadow = RoundedShadow {
            caster: card,
            sigma: PositiveScalar::new(8.0)?,
            color: WorkingColor::from_srgb_u8(0, 0, 0, 90),
            interior: ShadowInterior::Cut,
        };
        cards.push((card, inner, shadow));
    }
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(18, 20, 28, 255));
    draft.draw(|leaf| {
        for (card, inner, shadow) in cards {
            leaf.rounded_shadow(shadow);
            leaf.fill_rounded_rect(
                card,
                Paint::solid(WorkingColor::from_srgb_u8(42, 48, 62, 255)),
            );
            leaf.fill_band(
                card,
                inner,
                Paint::solid(WorkingColor::from_srgb_u8(120, 140, 180, 120)),
            );
        }
    });
    planner.plan_into(draft.finish_borrowed(), plan)
}

struct Spread {
    median: Duration,
    low: Duration,
    high: Duration,
}

impl Spread {
    fn of(mut samples: Vec<Duration>) -> Self {
        samples.sort();
        let at_per_mille = |per_mille: usize| samples[(samples.len() - 1) * per_mille / 1000];
        Self {
            median: at_per_mille(500),
            low: at_per_mille(100),
            high: at_per_mille(900),
        }
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "{} [{}, {}]",
            self.median.as_micros(),
            self.low.as_micros(),
            self.high.as_micros()
        )
    }
}

#[test]
fn a_50_card_frame_takes_one_pass_and_one_draw_and_uploads_its_instance_and_shape_records()
-> Result<(), LavapipeTestFailure> {
    let extent = PixelExtent::new(1280, 720)?;
    let mut session = FrameSession::default();
    let mut planner = FramePlanner::default();
    let mut plan = ExecutionPlan::empty(extent);
    let device = open_lavapipe_device()?;
    let mut backend = VulkanDrawBackend::new(&*PipelineCache::new(&device, None)?)?;
    let mut target = create_render_target(
        &device,
        vk::Extent2D {
            width: extent.width(),
            height: extent.height(),
        },
    )?;
    let mut frame = || -> Result<(Duration, FrameMetrics), LavapipeTestFailure> {
        let started = Instant::now();
        plan_50_card_frame(extent, &mut session, &mut planner, &mut plan)?;
        let plan_time = started.elapsed();
        let completed = backend.execute_plan(&mut target, &plan, ReadbackRequest::None)?;
        Ok((plan_time, completed.metrics))
    };
    for _ in 0..WARM_UP_FRAMES {
        let _warm_up: (Duration, FrameMetrics) = frame()?;
    }
    let samples = (0..MEASURED_FRAMES)
        .map(|_| frame())
        .collect::<Result<Vec<_>, _>>()?;
    let one_geometry_pass_with_one_run = (1, 1);
    let uploaded = uploaded_bytes_of(&plan);
    for (_, metrics) in &samples {
        assert_eq!(
            (metrics.pass_count, metrics.draw_calls),
            one_geometry_pass_with_one_run
        );
        assert_eq!(metrics.uploaded_bytes, uploaded);
    }
    let times: Vec<SubmissionTimes> = (samples.iter())
        .filter_map(|(_, metrics)| metrics.submission)
        .collect();
    assert_eq!(times.len(), MEASURED_FRAMES);
    let spread =
        |pick: fn(&SubmissionTimes) -> Duration| Spread::of(times.iter().map(pick).collect());
    eprintln!(
        "50-card 1280x720 steady frame over {MEASURED_FRAMES} frames after {WARM_UP_FRAMES} warm-up: \
         primitives={}, passes=1, draw_calls=1, uploaded_bytes={uploaded}; \
         median [p10, p90] in us: plan={}, prepare={}, record_and_submit={}, fence_wait={}",
        plan.metrics().primitive_count,
        Spread::of(samples.iter().map(|(plan_time, _)| *plan_time).collect()),
        spread(|times| times.prepare),
        spread(|times| times.record_and_submit),
        spread(|times| times.fence_wait),
    );
    Ok(())
}
