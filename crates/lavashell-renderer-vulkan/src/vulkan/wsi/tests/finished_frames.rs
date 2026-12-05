// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use crate::test_error::TestError;
use crate::test_presenting::presenting_backend;
use crate::vulkan::wsi::{DrawnFrame, SurfaceTarget};
use crate::vulkan::{HeadlessPresentation, PresentingBackend, VulkanRenderer};
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{DrawError, ExecutionPlan, PixelExtent};
use lavashell_platform::{FrameOutcome, SurfaceAlpha};
use lavashell_store::Store;
use lavashell_test_vulkan::HeadlessWindow;
use std::sync::Arc;

const SURFACE: PixelSize = PixelSize {
    width: 8,
    height: 8,
};

fn draw_empty_frame(
    gpu: &mut VulkanRenderer,
    target: &mut SurfaceTarget,
    backend: &mut PresentingBackend,
) -> Result<FrameOutcome, TestError> {
    let plan = ExecutionPlan::empty(PixelExtent::new(SURFACE.width, SURFACE.height)?);
    let drawn = gpu.draw_in(target, backend, SURFACE, None, |backend, target| {
        backend.execute_plan(target, &plan)
    })?;
    match drawn {
        DrawnFrame::Drawn { outcome, .. } => Ok(outcome),
        DrawnFrame::Skipped(skipped) => Ok(skipped.outcome()),
    }
}

fn frames_in_flight(target: &SurfaceTarget) -> usize {
    (target.chain.as_ref()).map_or(0, |chain| chain.frames.len())
}

#[test]
fn a_device_finishes_its_first_drawn_frame_before_the_draw_returns_and_pipelines_later_frames()
-> Result<(), TestError> {
    let mut gpu = VulkanRenderer::new(&HeadlessPresentation::with_surfaces(), &Store::default())?;
    let mut target = gpu.surface_target(Arc::new(HeadlessWindow), SurfaceAlpha::Opaque)?;
    let mut backend = presenting_backend(&gpu)?;
    assert!(!gpu.finished_a_frame);
    let first = draw_empty_frame(&mut gpu, &mut target, backend.as_mut())?;
    assert_eq!(first, FrameOutcome::Shown);
    assert!(gpu.finished_a_frame);
    assert_eq!(frames_in_flight(&target), 0);
    let second = draw_empty_frame(&mut gpu, &mut target, backend.as_mut())?;
    assert_eq!(second, FrameOutcome::Shown);
    assert_eq!(frames_in_flight(&target), 1);
    assert!(!gpu.lost_after_a_finished_frame());
    Ok(())
}

#[test]
fn a_device_whose_first_frame_failed_before_it_was_submitted_has_not_finished_a_frame()
-> Result<(), TestError> {
    let mut gpu = VulkanRenderer::new(&HeadlessPresentation::with_surfaces(), &Store::default())?;
    let mut target = gpu.surface_target(Arc::new(HeadlessWindow), SurfaceAlpha::Opaque)?;
    let mut backend = presenting_backend(&gpu)?;
    let failed = gpu.draw_in(&mut target, backend.as_mut(), SURFACE, None, |_, _| {
        Err::<(), _>(DrawError::TransformOverflow)
    });
    assert!(matches!(
        failed,
        Err(Error::DrawFrame(DrawError::TransformOverflow))
    ));
    assert!(!gpu.finished_a_frame);
    assert_eq!(frames_in_flight(&target), 0);
    assert!(!gpu.lost_after_a_finished_frame());
    let next = draw_empty_frame(&mut gpu, &mut target, backend.as_mut())?;
    assert_eq!(next, FrameOutcome::Shown);
    assert!(gpu.finished_a_frame);
    Ok(())
}
