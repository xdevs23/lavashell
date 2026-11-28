// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod damage;
mod parity;
mod render_target;

use ash::vk;
use lavashell_draw::{
    CanvasBackend, CompletedFrame, CornerRadii, DrawError, ExecutionPlan, FrameDraft, FramePlanner,
    FrameSceneRef, FrameSession, HostTarget, OutputColorSpace, PixelBuffer, PixelExtent, PixelRect,
    ReadbackRequest, RoundedRect, WorkingColor, WorkingImage, select_backend,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision, WriteCounts};
use lavashell_draw_vulkan::{BACKEND_NAME, VulkanDrawBackend, VulkanDrawError};
use lavashell_enum_values::enum_with_values;
use lavashell_store::{SelectionError, Store};
use lavashell_vulkan::{
    DebugMessenger, Device, DeviceFeature, DeviceRequest, Features, Instance, InstanceRequest,
    OfferedDevice, PipelineCache, RenderTarget,
};
use std::ffi::CStr;
use std::sync::{Arc, Mutex, PoisonError};

const CODE_STEP_BOUND: u8 = 1;
const WORKING_STEP_PER_WRITE: f64 = 1.0 / 1024.0;
const DEVICE_EXTENSIONS: [&CStr; 2] = [
    ash::khr::external_memory_fd::NAME,
    ash::khr::external_semaphore_fd::NAME,
];

#[derive(Debug, thiserror::Error)]
enum VulkanTestFailure {
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Backend(#[from] VulkanDrawError),
    #[error(transparent)]
    Vulkan(#[from] lavashell_vulkan::Error),
    #[error(transparent)]
    Buffer(#[from] lavashell_vulkan::BufferError),
    #[error("the store did not select a backend")]
    Selection(#[from] SelectionError<DrawError>),
    #[error("the machine does not offer a Vulkan device with a graphics queue")]
    NoGraphicsDevice,
    #[error("the graphics queue family index is outside the integer range Vulkan uses")]
    QueueFamily(#[from] std::num::TryFromIntError),
    #[error("the frame does not contain the pixels requested with {0:?}")]
    MissingPixels(ReadbackRequest),
    #[error("Vulkan reported errors: {0:?}")]
    Reported(Vec<String>),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum DualSourceBlending {
        Requested,
        Left,
    }

    const ALL;
}

struct Lavapipe {
    dual_source: DualSourceBlending,
    device: Arc<Device>,
    messenger: DebugMessenger,
    backend: VulkanDrawBackend,
}

static SHARED: Mutex<Option<Lavapipe>> = Mutex::new(None);

fn lavapipe_device(features: Features) -> Result<(Arc<Device>, DebugMessenger), VulkanTestFailure> {
    let instance = Instance::create(&InstanceRequest {
        api_version: vk::API_VERSION_1_2,
        extensions: &[ash::ext::debug_utils::NAME],
    })?;
    let messenger = DebugMessenger::new(&instance)?;
    let physical = instance.physical_device_with_driver(vk::DriverId::MESA_LLVMPIPE)?;
    let family = (physical.queue_families().iter())
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or(VulkanTestFailure::NoGraphicsDevice)?;
    let device = Device::create(
        physical,
        &DeviceRequest {
            queue_family: u32::try_from(family)?,
            extensions: &DEVICE_EXTENSIONS,
            features,
        },
    )?;
    Ok((device, messenger))
}

impl Lavapipe {
    fn new(dual_source: DualSourceBlending) -> Result<Self, VulkanTestFailure> {
        let features = match dual_source {
            DualSourceBlending::Requested => Features::new([DeviceFeature::DualSourceBlending]),
            DualSourceBlending::Left => Features::default(),
        };
        let (device, messenger) = lavapipe_device(features)?;
        let backend = VulkanDrawBackend::new(&*PipelineCache::new(&device, None)?)?;
        Ok(Self {
            dual_source,
            device,
            messenger,
            backend,
        })
    }

    fn require_no_reported_errors(&self) -> Result<(), VulkanTestFailure> {
        let errors = self.messenger.errors();
        if errors.is_empty() {
            Ok(())
        } else {
            Err(VulkanTestFailure::Reported(errors))
        }
    }
}

fn on_lavapipe<Tested>(
    dual_source: DualSourceBlending,
    test: impl FnOnce(&mut Lavapipe) -> Result<Tested, VulkanTestFailure>,
) -> Result<Tested, VulkanTestFailure> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    let lavapipe = match shared.take() {
        Some(kept) if kept.dual_source == dual_source => shared.insert(kept),
        replaced => {
            drop(replaced);
            shared.insert(Lavapipe::new(dual_source)?)
        }
    };
    let tested = test(lavapipe);
    lavapipe.require_no_reported_errors()?;
    tested
}

fn with_lavapipe<Tested>(
    test: impl FnOnce(&mut Lavapipe) -> Result<Tested, VulkanTestFailure>,
) -> Result<Tested, VulkanTestFailure> {
    on_lavapipe(DualSourceBlending::Requested, test)
}

fn without_shared_lavapipe<Tested>(
    test: impl FnOnce() -> Result<Tested, VulkanTestFailure>,
) -> Result<Tested, VulkanTestFailure> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    drop(shared.take());
    test()
}

fn offered(device: Arc<Device>) -> Store {
    let mut offered = Store::default();
    offered.layer(|layer: &mut OfferedDevice| layer.offer(device));
    offered
}

fn registered() -> Store {
    let mut store = Store::default();
    lavashell_draw_reference::register::register(&mut store);
    lavashell_draw_vulkan::register::register(&mut store);
    store
}

fn rect(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<PixelRect, DrawError> {
    PixelRect::from_edges(min_x, min_y, max_x, max_y)
}

fn rounded(edges: [f64; 4], radius: f64) -> Result<RoundedRect, DrawError> {
    let [min_x, min_y, max_x, max_y] = edges;
    Ok(RoundedRect::new(
        rect(min_x, min_y, max_x, max_y)?,
        CornerRadii::uniform(radius)?,
    ))
}

fn record(
    session: &mut FrameSession,
    extent: PixelExtent,
    build: impl FnOnce(&mut FrameDraft<'_>),
) -> FrameSceneRef<'_> {
    let mut draft = session.begin(extent);
    draft.clear(WorkingColor::from_srgb_u8(18, 22, 30, 255));
    build(&mut draft);
    draft.finish_borrowed()
}

fn output_of(frame: &CompletedFrame) -> Result<&PixelBuffer, VulkanTestFailure> {
    (frame.readback.output()).ok_or(VulkanTestFailure::MissingPixels(
        ReadbackRequest::OutputPixels,
    ))
}

fn working_of(frame: &CompletedFrame) -> Result<&WorkingImage, VulkanTestFailure> {
    (frame.readback.working()).ok_or(VulkanTestFailure::MissingPixels(
        ReadbackRequest::WorkingPixels,
    ))
}

#[derive(Clone, Copy, Debug)]
struct WorkingExcess {
    ratio: f64,
    at: (u32, u32),
}

#[derive(Clone, Copy, Debug)]
struct Parity {
    output_code_steps: u8,
    working: WorkingExcess,
}

impl Parity {
    fn assert_within_bounds(self, scene_name: &str) {
        assert!(
            self.output_code_steps <= CODE_STEP_BOUND,
            "{scene_name}: the Vulkan output differs from the reference by {} code steps",
            self.output_code_steps
        );
        assert!(
            self.working.ratio <= 1.0,
            "{scene_name}: at {:?} the Vulkan working target differs from the reference by {} times the bound for the writes that reach the pixel",
            self.working.at,
            self.working.ratio
        );
    }
}

fn draw_planned(
    backend: &mut dyn CanvasBackend<HostTarget>,
    scene: FrameSceneRef<'_>,
    space: OutputColorSpace,
) -> Result<(ExecutionPlan, CompletedFrame), VulkanTestFailure> {
    let plan = FramePlanner::default().plan(scene)?;
    let mut target = HostTarget::new(scene.extent(), space);
    let drawn =
        backend.execute_plan(&mut target, &plan, ReadbackRequest::WorkingAndOutputPixels)?;
    Ok((plan, drawn))
}

fn reference_frame(
    precision: ReferencePrecision,
    scene: FrameSceneRef<'_>,
    space: OutputColorSpace,
) -> Result<CompletedFrame, VulkanTestFailure> {
    let mut target = HostTarget::new(scene.extent(), space);
    Ok(ReferenceBackend::new(precision).evaluate_direct_oracle(
        &mut target,
        scene,
        ReadbackRequest::WorkingAndOutputPixels,
    )?)
}

fn parity_on(
    lavapipe: &mut Lavapipe,
    scene: FrameSceneRef<'_>,
) -> Result<Parity, VulkanTestFailure> {
    let space = OutputColorSpace::SrgbRgba8;
    let (plan, drawn) = draw_planned(&mut lavapipe.backend, scene, space)?;
    let exact = reference_frame(ReferencePrecision::ExactF64, scene, space)?;
    let stored = reference_frame(ReferencePrecision::WorkingRgba16F, scene, space)?;
    let writes = WriteCounts::of(&plan)?;
    Ok(Parity {
        output_code_steps: max_code_steps(output_of(&drawn)?, output_of(&exact)?)?,
        working: working_excess(working_of(&drawn)?, working_of(&stored)?, &writes),
    })
}

fn parity_with_reference(scene: FrameSceneRef<'_>) -> Result<Parity, VulkanTestFailure> {
    with_lavapipe(|lavapipe| parity_on(lavapipe, scene))
}

fn max_code_steps(drawn: &PixelBuffer, reference: &PixelBuffer) -> Result<u8, VulkanTestFailure> {
    let mut steps = 0;
    for (x, y) in drawn.extent().pixels() {
        let (a, b) = (drawn.pixel_rgba8(x, y)?, reference.pixel_rgba8(x, y)?);
        steps = (a.iter().zip(b)).fold(steps, |most, (a, b)| most.max(a.abs_diff(b)));
    }
    Ok(steps)
}

fn working_excess(
    drawn: &WorkingImage,
    reference: &WorkingImage,
    writes: &WriteCounts,
) -> WorkingExcess {
    let mut worst = WorkingExcess {
        ratio: 0.0,
        at: (0, 0),
    };
    for (x, y) in drawn.extent().pixels() {
        let (drawn, reference) = (drawn.pixel(x, y), reference.pixel(x, y));
        for (drawn, reference) in drawn.channels().into_iter().zip(reference.channels()) {
            let error = (drawn - reference).abs();
            let bound =
                WORKING_STEP_PER_WRITE * reference.abs().max(1.0) * f64::from(writes.at(x, y));
            let ratio = if error == 0.0 { 0.0 } else { error / bound };
            if ratio.is_nan() || ratio > worst.ratio {
                worst = WorkingExcess { ratio, at: (x, y) };
            }
        }
    }
    worst
}

fn max_scaled_working_error(drawn: &WorkingImage, reference: &WorkingImage) -> f64 {
    (drawn.pixels().iter().zip(reference.pixels()))
        .flat_map(|(a, b)| a.channels().into_iter().zip(b.channels()))
        .map(|(drawn, reference)| (drawn - reference).abs() / reference.abs().max(1.0))
        .fold(0.0, f64::max)
}

#[test]
fn store_selects_vulkan_over_reference_by_rank() -> Result<(), VulkanTestFailure> {
    without_shared_lavapipe(|| {
        let (device, _device_messages) = lavapipe_device(Features::default())?;
        let selected = select_backend::<HostTarget>(&registered(), &offered(device))?;
        assert_eq!(selected.name, BACKEND_NAME, "{:?}", selected.passed_over);
        Ok(())
    })
}

#[test]
fn store_selects_reference_when_the_machine_does_not_offer_a_device()
-> Result<(), VulkanTestFailure> {
    let selected = select_backend::<HostTarget>(&registered(), &Store::default())?;
    assert_eq!(
        selected.name,
        lavashell_draw_reference::REFERENCE_BACKEND_NAME
    );
    Ok(())
}

#[test]
fn store_selects_vulkan_for_a_render_target_only_when_a_device_is_offered()
-> Result<(), VulkanTestFailure> {
    without_shared_lavapipe(|| {
        let (device, _device_messages) = lavapipe_device(Features::default())?;
        let selected = select_backend::<RenderTarget>(&registered(), &offered(device))?;
        assert_eq!(selected.name, BACKEND_NAME, "{:?}", selected.passed_over);
        Ok(())
    })?;
    let without_device = select_backend::<RenderTarget>(&registered(), &Store::default());
    assert!(matches!(
        without_device,
        Err(SelectionError::NoneAvailable { failures }) if failures.is_empty()
    ));
    Ok(())
}
