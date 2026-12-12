// SPDX-License-Identifier: GPL-3.0-only
mod async_compile;
mod axis_routing;
mod calibrated_cache;
mod format_workloads;

use super::*;
use crate::VulkanDrawBackend;
use crate::frame_slots::FrameCompletion;
use crate::pipelines::WORKING_FORMAT;
use crate::test_device::{DeviceTestFailure, create_render_target, open_test_device};
use ash::vk;
use lavashell_draw::{
    AffineTransform, BackdropBlur, BlurEdgeMode, CornerRadii, DrawError, ExecutionPlan, FillRule,
    FramePlanner, FrameSession, GlyphFaceId, GlyphMask, GlyphMaskKey, GlyphMaskKind,
    GlyphMaskPixels, GlyphMasks, GlyphPositioning, GlyphRun, GradientExtend, GradientKind,
    GradientSpec, GradientStop, GradientStops, Group, ImageBrush, ImageHandle, ImageSampling,
    ImageSource, InterpolationSpace, Paint, PathCommand, PathContour, PathData, PixelExtent,
    PixelRect, PositionedGlyph, PositiveScalar, ProgramLayer, RetainedLeaf, RoundedRect,
    RoundedShadow, RunGlyph, ShadowInterior, UnitInterval, VectorPoint, WorkingColor, WorkingImage,
    WorkingPixel,
};
use lavashell_draw_shaders::{MenuGroup, MenuGroups};
use lavashell_enum_values::FlagSet;
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_test_draw_reference::from_f16_bits;
use lavashell_test_vulkan_readback::{
    ImageContents, ReadableImageRequest, ReadableTarget, Reader, TargetRest,
};
use lavashell_vulkan::{Device, PipelineCache, RenderTarget};
use std::num::NonZeroU64;
use std::time::Duration;

const SIDE: u32 = 96;

fn solid(red: u8, green: u8, blue: u8, alpha: u8) -> Paint {
    Paint::solid(WorkingColor::from_srgb_u8(red, green, blue, alpha))
}

fn rounded(edges: [f64; 4], radius: f64) -> Result<RoundedRect, DrawError> {
    let [left, top, right, bottom] = edges;
    Ok(RoundedRect::new(
        PixelRect::from_edges(left, top, right, bottom)?,
        CornerRadii::uniform(radius)?,
    ))
}

fn wedge() -> Result<Arc<PathData>, DrawError> {
    let point = |x, y| VectorPoint::new(x, y);
    Ok(Arc::new(PathData::from_contours(vec![PathContour::new(
        vec![
            PathCommand::MoveTo(point(52.0, 50.0)?),
            PathCommand::LineTo(point(90.0, 62.0)?),
            PathCommand::QuadTo(point(70.0, 94.0)?, point(56.0, 88.0)?),
            PathCommand::Close,
        ],
    )])))
}

const GLYPH_WIDTH: u32 = 7;
const GLYPH_HEIGHT: u32 = 11;

struct GradedMasks;

impl GlyphMasks for GradedMasks {
    fn outline(&self, _: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        Ok(None)
    }

    fn rasterize(&self, key: &GlyphMaskKey) -> Result<Option<GlyphMask>, ErasedFailure> {
        let extent = PixelExtent::new(GLYPH_WIDTH, GLYPH_HEIGHT).map_err(ErasedFailure::of)?;
        let [seed, ..] = key.glyph.to_le_bytes();
        let levels = std::iter::successors(Some(seed), |level| Some(level.wrapping_add(23)))
            .take(extent.pixel_count())
            .collect();
        GlyphMask::new(0, 0, extent, GlyphMaskPixels::R8(levels))
            .map(Some)
            .map_err(ErasedFailure::of)
    }
}

fn glyphs(face: GlyphFaceId, left: f64, top: f64) -> Result<Arc<GlyphRun>, DeviceTestFailure> {
    let (width, height) = (f64::from(GLYPH_WIDTH), f64::from(GLYPH_HEIGHT));
    let positioned = (0..6_u32)
        .map(|glyph| {
            let at = left + f64::from(glyph) * (width + 1.0);
            Ok(PositionedGlyph {
                glyph: RunGlyph {
                    face,
                    glyph,
                    size: PositiveScalar::new(height)?,
                },
                origin: VectorPoint::new(at, top)?,
                ink: PixelRect::from_edges(at, top, at + width, top + height)?,
            })
        })
        .collect::<Result<Vec<_>, DrawError>>()?;
    let run = GlyphRun::new(
        positioned,
        GlyphPositioning::QuarterPixel,
        GlyphMaskKind::Grayscale,
        Arc::new(GradedMasks),
    )?;
    Ok(Arc::new(
        run.ok_or(DeviceTestFailure::Missing("glyph run"))?,
    ))
}

fn gradient() -> Result<Paint, DrawError> {
    let point = |x, y| VectorPoint::new(x, y);
    let stops = GradientStops::new(
        GradientStop::new(
            UnitInterval::ZERO,
            WorkingColor::from_srgb_u8(250, 90, 40, 210),
        ),
        vec![GradientStop::new(
            UnitInterval::ONE,
            WorkingColor::from_srgb_u8(40, 120, 240, 150),
        )],
    )?;
    Ok(Paint::gradient(Arc::new(GradientSpec::new(
        GradientKind::Linear {
            start: point(8.0, 60.0)?,
            end: point(88.0, 92.0)?,
        },
        stops,
        GradientExtend::Clamp,
        InterpolationSpace::Oklab,
    )?)))
}

fn checkered() -> Result<ImageHandle, DeviceTestFailure> {
    let pixels = (0..8 * 8_u32)
        .map(|at| WorkingPixel::new([f64::from(at % 2), 0.5, f64::from(at % 3) / 2.0, 0.8]))
        .collect::<Result<Vec<_>, _>>()?;
    let image = WorkingImage::from_pixels(PixelExtent::new(8, 8)?, pixels)?;
    ImageHandle::new(Arc::new(image)).ok_or(DeviceTestFailure::ImageIdsUsedUp)
}

fn image_brush(image: &ImageHandle, edges: [f64; 4]) -> Result<ImageBrush, DrawError> {
    let [left, top, right, bottom] = edges;
    Ok(ImageBrush {
        image: ImageSource::Decoded {
            image: image.clone(),
            sampling: ImageSampling::Linear,
        },
        source: PixelRect::from_extent(image.pixels().extent()),
        destination: PixelRect::from_edges(left, top, right, bottom)?,
    })
}

fn every_class_scene() -> Result<ExecutionPlan, DeviceTestFailure> {
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
    draft.clear(WorkingColor::from_srgb_u8(20, 24, 32, 255));
    let sharp = RoundedRect::sharp(PixelRect::from_edges(4.0, 4.0, 60.0, 40.0)?);
    let card = rounded([10.5, 12.25, 70.75, 58.5], 9.0)?;
    let clip = rounded([30.0, 20.0, 92.0, 80.0], 14.0)?;
    let inner = rounded([16.0, 18.0, 64.0, 52.0], 5.0)?;
    let shadow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(3.0)?,
        color: WorkingColor::from_srgb_u8(0, 0, 0, 150),
        interior: ShadowInterior::Cut,
    };
    let blur = BackdropBlur {
        region: rounded([40.0, 6.0, 90.0, 40.0], 10.0)?,
        sigma: PositiveScalar::new(2.5)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: Some(WorkingColor::from_srgb_u8(240, 240, 255, 40)),
    };
    let faded = Group::with_opacity(UnitInterval::new(0.6)?);
    let path = wedge()?;
    let face = GlyphFaceId::next().ok_or(DeviceTestFailure::FaceIdsUsedUp)?;
    let (text, clipped_text) = (glyphs(face, 4.0, 62.0)?, glyphs(face, 34.0, 44.0)?);
    let shaded = gradient()?;
    let image = checkered()?;
    let (picture, clipped_picture) = (
        image_brush(&image, [6.0, 76.0, 30.0, 94.0])?,
        image_brush(&image, [60.5, 54.25, 90.0, 78.0])?,
    );
    let banner = rounded([4.0, 60.0, 50.0, 92.0], 6.0)?;
    draft.draw(|leaf| {
        leaf.fill_rounded_rect(sharp, solid(220, 60, 40, 200));
        leaf.rounded_shadow(shadow);
        leaf.fill_rounded_rect(card, solid(60, 160, 220, 180));
        leaf.fill_band(card, inner, solid(250, 220, 90, 160));
        leaf.clipped(clip, |inside| {
            inside.fill_rounded_rect(card, solid(120, 220, 110, 170));
            inside.fill_path(
                Arc::clone(&path),
                FillRule::NonZero,
                solid(240, 120, 200, 190),
            );
        });
        leaf.fill_path(path, FillRule::EvenOdd, solid(90, 90, 250, 120));
        leaf.fill_rounded_rect(banner, shaded.clone());
        leaf.draw_glyphs(Arc::clone(&text), solid(250, 250, 250, 255));
        leaf.draw_glyphs(text, shaded.clone());
        leaf.draw_image(picture);
        leaf.clipped(clip, |inside| {
            inside.fill_rounded_rect(inner, shaded);
            inside.draw_glyphs(clipped_text, solid(20, 20, 20, 230));
            inside.draw_image(clipped_picture);
        });
        leaf.backdrop_blur(blur);
        leaf.grouped(faded, |group| {
            group.fill_rounded_rect(inner, solid(255, 255, 255, 230));
        });
    });
    Ok(FramePlanner::default().plan(draft.finish_borrowed())?)
}

const SIDE_EXTENT: vk::Extent2D = vk::Extent2D {
    width: SIDE,
    height: SIDE,
};

const WORKING_SPACE: vk::ColorSpaceKHR = vk::ColorSpaceKHR::BT2020_LINEAR_EXT;

const READABLE_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::COLOR_ATTACHMENT.as_raw()
        | vk::ImageUsageFlags::TRANSFER_SRC.as_raw()
        | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

fn awaited(
    backend: &mut VulkanDrawBackend,
    target: &mut RenderTarget,
    plan: &ExecutionPlan,
) -> Result<(), DeviceTestFailure> {
    let drawn = backend.draw_frame(target, plan, FrameCompletion::Awaited)?;
    assert!(drawn.submitted_until_finished.is_some());
    Ok(())
}

fn drawn(backend: &mut VulkanDrawBackend, plan: &ExecutionPlan) -> Result<(), DeviceTestFailure> {
    let mut target = create_render_target(&backend.resources.device, SIDE_EXTENT)?;
    let drawn = awaited(backend, &mut target, plan);
    backend.retire_surface(target.key());
    drawn
}

fn readable_working_target(
    device: &Arc<Device>,
    reader: &mut Reader,
) -> Result<ReadableTarget, DeviceTestFailure> {
    let request = ReadableImageRequest {
        format: WORKING_FORMAT,
        extent: SIDE_EXTENT,
        usage: READABLE_USAGE,
        contents: ImageContents::Discarded,
    };
    let resting = TargetRest::Kept(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
    Ok(reader.target(device, &request, WORKING_SPACE, resting)?)
}

fn read_working(
    backend: &mut VulkanDrawBackend,
    reader: &mut Reader,
    target: &mut ReadableTarget,
    plan: &ExecutionPlan,
) -> Result<WorkingImage, DeviceTestFailure> {
    target.draw(|frame| awaited(backend, frame, plan))??;
    let bytes = reader.read(target)?;
    let (texels, _partial_texel) = bytes.as_chunks::<8>();
    let pixels = (texels.iter())
        .map(|texel| from_f16_bits(bytemuck::cast(*texel)))
        .collect::<Result<_, _>>()?;
    Ok(WorkingImage::from_pixels(
        PixelExtent::new(SIDE, SIDE)?,
        pixels,
    )?)
}

fn working(
    backend: &mut VulkanDrawBackend,
    plan: &ExecutionPlan,
) -> Result<WorkingImage, DeviceTestFailure> {
    let device = Arc::clone(&backend.resources.device);
    let mut reader = Reader::new(&device)?;
    let mut target = readable_working_target(&device, &mut reader)?;
    let image = read_working(backend, &mut reader, &mut target, plan);
    backend.retire_surface(target.key());
    image
}

fn smaller_groups_much_faster() -> Result<CostTable, DeviceTestFailure> {
    let mut costs = CostTable::new(NonZeroU64::try_from(65_536_u64)?);
    for group in MenuGroup::ALL {
        let micros = match group {
            MenuGroup::Rects => 100,
            MenuGroup::PartialRects => 125,
            MenuGroup::AxisRounded => 150,
            MenuGroup::PureShadows | MenuGroup::RectGradients => 200,
            MenuGroup::Curves => 250,
            MenuGroup::Shadows | MenuGroup::Gradients | MenuGroup::Fields => 400,
            MenuGroup::Clipped => 600,
            MenuGroup::Paths | MenuGroup::ClippedGradients => 700,
            MenuGroup::Full => 1000,
        };
        for class in MenuGroup::ALL {
            if group.group().serves(class.group().features()) {
                costs.set_drawing(group, class, Duration::from_micros(micros));
            }
        }
        if group != MenuGroup::Full {
            costs.set_switching(group, Duration::ZERO);
        }
    }
    Ok(costs)
}

struct StoredRouting {
    backend: VulkanDrawBackend,
    measured: MeasuredShaderCalibration,
    key: CalibrationKey,
}

fn started_over(
    probes: ShaderProbes,
    record_of: impl FnOnce(vk::PhysicalDeviceProperties) -> Result<Vec<u8>, DeviceTestFailure>,
) -> Result<StoredRouting, DeviceTestFailure> {
    let device = open_test_device()?;
    let properties = device.physical_device().properties();
    let key = CalibrationKey::of(&properties);
    let record = record_of(properties)?;
    let measured = MeasuredShaderCalibration::default();
    let store = CalibrationStore::new(key, measured.clone());
    let backend = VulkanDrawBackend::calibrating_shader_groups(
        &PipelineCache::new(&device, None)?,
        &ProgramLayer::default(),
        store,
        Some(&record),
        probes,
    )?;
    Ok(StoredRouting {
        backend,
        measured,
        key,
    })
}

fn calibration_of(backend: &mut VulkanDrawBackend) -> Option<&mut CalibrationState> {
    (backend.resources.routing.calibration.as_mut()).map(|calibration| &mut calibration.state)
}

#[test]
fn every_menu_partition_draws_the_working_pixels_the_full_group_draws()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let mut backend =
        VulkanDrawBackend::probing(Pipelines::new(&cache, &ProgramLayer::default())?)?;
    let plan = every_class_scene()?;
    let mut reader = Reader::new(&device)?;
    let mut target = readable_working_target(&device, &mut reader)?;
    backend.route_by(Arc::new(Partition::full()));
    let full = read_working(&mut backend, &mut reader, &mut target, &plan);
    let checked = full.and_then(|full| {
        let smallest_serving = |_menu, _needs| Some(0);
        for members in MenuGroups::partitions() {
            backend.route_by(Arc::new(Partition::of(members, smallest_serving)));
            let drawn = read_working(&mut backend, &mut reader, &mut target, &plan)?;
            assert!(drawn == full, "{members:?}");
        }
        Ok(())
    });
    backend.retire_surface(target.key());
    checked
}

#[test]
fn axis_rrect_band_and_cutout_draw_identical_working_pixels_under_full_and_specialized_partitions()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let cache = PipelineCache::new(&device, None)?;
    let mut backend =
        VulkanDrawBackend::probing(Pipelines::new(&cache, &ProgramLayer::default())?)?;
    let mut session = FrameSession::default();
    let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
    draft.clear(WorkingColor::from_srgb_u8(20, 24, 32, 255));
    let card = rounded([14.25, 16.5, 80.75, 62.25], 12.0)?;
    let inner = rounded([19.25, 21.5, 75.75, 57.25], 7.0)?;
    let pill = rounded([8.5, 66.25, 88.25, 88.75], 11.0)?;
    let shadow = RoundedShadow {
        caster: card,
        sigma: PositiveScalar::new(24.0)?,
        color: WorkingColor::from_srgb_u8(240, 230, 210, 190),
        interior: ShadowInterior::Cut,
    };
    let shaded = gradient()?;
    let parent_clip = rounded([4.0, 4.0, 92.0, 92.0], 18.0)?;
    let enclosed_shape = rounded([0.0, 0.0, 40.0, 20.0], 6.0)?;
    let corner_shape = rounded([0.0, 0.0, 28.0, 24.0], 6.0)?;
    let enclosed_child = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(enclosed_shape, shaded.clone());
    })?;
    let corner_child = RetainedLeaf::record(|leaf| {
        leaf.fill_rounded_rect(corner_shape, solid(230, 90, 80, 220));
    })?;
    let enclosed_shift = AffineTransform::translation(26.0, 34.0)?;
    let corner_shift = AffineTransform::translation(4.0, 4.0)?;
    draft.draw(|leaf| {
        leaf.rounded_shadow(shadow);
        leaf.fill_rounded_rect(card, solid(60, 150, 220, 220));
        leaf.fill_band(card, inner, solid(245, 200, 75, 210));
        leaf.fill_rounded_rect(pill, shaded);
        leaf.clipped(parent_clip, |clipped| {
            clipped.transformed(enclosed_shift, |at| at.place_retained(&enclosed_child));
            clipped.transformed(corner_shift, |at| at.place_retained(&corner_child));
        });
    });
    let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
    let mut reader = Reader::new(&device)?;
    let mut target = readable_working_target(&device, &mut reader)?;
    backend.route_by(Arc::new(Partition::full()));
    let full = read_working(&mut backend, &mut reader, &mut target, &plan);
    let checked = full.and_then(|full| {
        backend.route_by(Arc::new(Partition::specialized()));
        let specialized = read_working(&mut backend, &mut reader, &mut target, &plan)?;
        assert_eq!(specialized, full);
        Ok(())
    });
    backend.retire_surface(target.key());
    checked
}

#[test]
fn a_stored_calibration_routes_the_first_frame_by_its_partition_without_probing()
-> Result<(), DeviceTestFailure> {
    let members = MenuGroups::new([MenuGroup::Rects, MenuGroup::Curves, MenuGroup::Full]);
    let mut stored = started_over(ShaderProbes::Allowed, |properties| {
        Ok(StoredCalibration::encode(
            &smaller_groups_much_faster()?,
            members,
            &CalibrationKey::of(&properties),
        )?)
    })?;
    assert_eq!(
        stored.backend.resources.routing.partition.members(),
        members
    );
    let _drawn_pixels_are_not_the_subject = working(&mut stored.backend, &every_class_scene()?)?;
    assert!(matches!(
        calibration_of(&mut stored.backend),
        Some(CalibrationState::Calibrated { link: None, .. })
    ));
    assert_eq!(stored.measured.take(), None);
    Ok(())
}

#[test]
fn a_calibration_stored_by_another_driver_is_measured_again_from_the_specialized_partition_after_one_frame()
-> Result<(), DeviceTestFailure> {
    let mut stored = started_over(ShaderProbes::Allowed, |properties| {
        let another_driver = vk::PhysicalDeviceProperties {
            driver_version: properties.driver_version.wrapping_add(1),
            ..properties
        };
        Ok(StoredCalibration::encode(
            &smaller_groups_much_faster()?,
            MenuGroups::new(MenuGroup::ALL),
            &CalibrationKey::of(&another_driver),
        )?)
    })?;
    assert_eq!(
        *stored.backend.resources.routing.partition,
        Partition::specialized()
    );
    assert!(matches!(
        calibration_of(&mut stored.backend),
        Some(CalibrationState::BeforeAFinishedFrame)
    ));
    let _drawn_pixels_are_not_the_subject = working(&mut stored.backend, &every_class_scene()?)?;
    assert!(matches!(
        calibration_of(&mut stored.backend),
        Some(CalibrationState::Probing(ProbeLink {
            handle: Some(_),
            ..
        }))
    ));
    Ok(())
}

#[test]
fn a_cheaper_partition_found_by_an_evaluation_is_prebuilt_by_the_worker_into_the_renderer_cache_and_routes_the_next_frame()
-> Result<(), DeviceTestFailure> {
    let costs = smaller_groups_much_faster()?;
    let mut stored = started_over(ShaderProbes::Allowed, |properties| {
        Ok(StoredCalibration::encode(
            &costs,
            MenuGroups::new([MenuGroup::Full]),
            &CalibrationKey::of(&properties),
        )?)
    })?;
    let plan = every_class_scene()?;
    let full = working(&mut stored.backend, &plan)?;
    for _ in 1..FRAMES_BETWEEN_EVALUATIONS {
        drawn(&mut stored.backend, &plan)?;
    }
    let renderer_cache = Arc::clone(stored.backend.resources.pipelines.cache());
    let built_by_the_renderer = renderer_cache.pipelines_built();
    let Some(CalibrationState::Calibrated {
        link: Some(link),
        pending_prebuild: Some(pending),
        ..
    }) = calibration_of(&mut stored.backend)
    else {
        return Err(DeviceTestFailure::Missing("a prebuild request"));
    };
    assert!(!pending.is_empty());
    link.join();
    let built_by_the_worker = link.built_pipelines.cache().pipelines_built();
    assert_ne!(built_by_the_worker, 0);
    assert_eq!(renderer_cache.pipelines_built(), built_by_the_renderer);
    assert_eq!(
        *stored.backend.resources.routing.partition,
        Partition::full()
    );
    assert_eq!(working(&mut stored.backend, &plan)?, full);
    assert_eq!(
        renderer_cache.pipelines_built(),
        built_by_the_renderer + built_by_the_worker
    );
    let routed = Arc::clone(&stored.backend.resources.routing.partition);
    assert_ne!(*routed, Partition::full());
    let published = stored.measured.take();
    let restored =
        (published.as_deref()).map(|record| StoredCalibration::decode(record, &stored.key));
    assert_eq!(
        restored,
        Some(Ok(StoredCalibration {
            costs,
            members: routed.members()
        }))
    );
    Ok(())
}

fn without_a_stored_calibration(
    device: &Arc<Device>,
    probes: ShaderProbes,
) -> Result<VulkanDrawBackend, DeviceTestFailure> {
    let key = CalibrationKey::of(&device.physical_device().properties());
    let store = CalibrationStore::new(key, MeasuredShaderCalibration::default());
    Ok(VulkanDrawBackend::calibrating_shader_groups(
        &PipelineCache::new(device, None)?,
        &ProgramLayer::default(),
        store,
        None,
        probes,
    )?)
}

fn submitted(
    backend: &mut VulkanDrawBackend,
    target: &mut RenderTarget,
    plan: &ExecutionPlan,
) -> Result<(), DeviceTestFailure> {
    let drawn = backend.draw_frame(target, plan, FrameCompletion::Submitted)?;
    assert!(drawn.submitted_until_finished.is_none());
    Ok(())
}

#[test]
fn a_backend_without_a_stored_calibration_draws_its_first_frame_with_the_specialized_partition_and_then_probes()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut backend = without_a_stored_calibration(&device, ShaderProbes::Allowed)?;
    assert_eq!(
        *backend.resources.routing.partition,
        Partition::specialized()
    );
    assert!(matches!(
        calibration_of(&mut backend),
        Some(CalibrationState::BeforeAFinishedFrame)
    ));
    let _drawn_pixels_are_not_the_subject = working(&mut backend, &every_class_scene()?)?;
    assert!(matches!(
        calibration_of(&mut backend),
        Some(CalibrationState::Probing(ProbeLink {
            handle: Some(_),
            ..
        }))
    ));
    Ok(())
}

#[test]
fn a_backend_without_a_stored_calibration_starts_probing_only_once_one_of_its_frames_finished()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut backend = without_a_stored_calibration(&device, ShaderProbes::Allowed)?;
    let plan = every_class_scene()?;
    let mut target = create_render_target(&device, SIDE_EXTENT)?;
    submitted(&mut backend, &mut target, &plan)?;
    assert!(matches!(
        calibration_of(&mut backend),
        Some(CalibrationState::BeforeAFinishedFrame)
    ));
    device.wait_idle()?;
    submitted(&mut backend, &mut target, &plan)?;
    backend.retire_surface(target.key());
    assert!(matches!(
        calibration_of(&mut backend),
        Some(CalibrationState::Probing(ProbeLink {
            handle: Some(_),
            ..
        }))
    ));
    Ok(())
}

#[test]
fn a_backend_forbidden_to_probe_without_a_stored_calibration_keeps_the_specialized_partition_and_never_probes()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut backend = without_a_stored_calibration(&device, ShaderProbes::Forbidden)?;
    drawn(&mut backend, &every_class_scene()?)?;
    drawn(&mut backend, &every_class_scene()?)?;
    assert_eq!(
        *backend.resources.routing.partition,
        Partition::specialized()
    );
    assert!(calibration_of(&mut backend).is_none());
    Ok(())
}

#[test]
fn a_backend_forbidden_to_probe_routes_by_its_stored_calibration_and_never_probes()
-> Result<(), DeviceTestFailure> {
    let members = MenuGroups::new([MenuGroup::Rects, MenuGroup::Curves, MenuGroup::Full]);
    let mut stored = started_over(ShaderProbes::Forbidden, |properties| {
        Ok(StoredCalibration::encode(
            &smaller_groups_much_faster()?,
            members,
            &CalibrationKey::of(&properties),
        )?)
    })?;
    let plan = every_class_scene()?;
    for _ in 0..=FRAMES_BETWEEN_EVALUATIONS {
        drawn(&mut stored.backend, &plan)?;
    }
    assert_eq!(
        stored.backend.resources.routing.partition.members(),
        members
    );
    assert!(calibration_of(&mut stored.backend).is_none());
    assert_eq!(stored.measured.take(), None);
    Ok(())
}
