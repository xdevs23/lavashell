// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::FrameTiming;
use lavashell_core::frame::GpuFrameTime;
use lavashell_draw::{FrameId, FrameTimings, PassTiming, PassTimings, UntimedPasses};

#[test]
fn a_frame_measured_on_the_gpu_labels_every_pass_and_its_time_comes_back_for_its_surface()
-> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    screen.painter.time_gpu_frames(FrameTiming::Measured);
    screen.painter.time_passes_on(Ok(()));
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    let labels: Vec<_> = (screen.plan.passes().iter())
        .map(|pass| pass.timing_labels().to_vec())
        .collect();
    let Some([label]) = labels.first().map(Vec::as_slice) else {
        return Err(TestError::Unexpected("one label on the first pass"));
    };
    assert!(
        labels.iter().all(|labels| labels == &[*label]),
        "{labels:?}"
    );
    let elapsed = Duration::from_micros(40);
    let timing = PassTiming {
        label: *label,
        elapsed,
    };
    let frame = FrameId::numbered(0);
    screen.painter.record_gpu_timings(
        surface()?,
        &Ok(PassTimings {
            drawn: frame,
            finished: vec![FrameTimings {
                frame,
                passes: vec![timing],
            }],
        }),
    );
    let measured = GpuFrameTime {
        sequence: 1,
        elapsed,
    };
    assert_eq!(
        screen.painter.take_gpu_frame_time(surface()?),
        Some(measured)
    );
    Ok(())
}

#[test]
fn a_frame_not_measured_on_the_gpu_carries_no_label() -> Result<(), TestError> {
    let mut screen = Screen::unscaled()?;
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    assert!(
        (screen.plan.passes().iter()).all(|pass| pass.timing_labels().is_empty()),
        "{:?}",
        screen.plan.passes()
    );
    Ok(())
}

#[test]
fn a_frame_measured_on_a_backend_that_cannot_time_passes_carries_no_label() -> Result<(), TestError>
{
    let mut screen = Screen::unscaled()?;
    screen.painter.time_gpu_frames(FrameTiming::Measured);
    let untimed = UntimedPasses::DrawnOnTheCpu { backend: "cpu" };
    screen.painter.time_passes_on(Err(untimed));
    let card = fill(rect(2.0, 2.0, 10.0, 10.0), CARD);
    screen.paint_all(&tree([leaf(1, None, vec![card])?])?)?;
    assert!(
        (screen.plan.passes().iter()).all(|pass| pass.timing_labels().is_empty()),
        "{:?}",
        screen.plan.passes()
    );
    Ok(())
}
