// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell::core::frame::{FrameStage, FrameTime, RenderStats, ThreadCpuClockError};
use lavashell::core::id_counter::IdsExhausted;
use lavashell::core::surface::SurfaceIds;
use lavashell::core::view::ViewStats;
use lavashell::frame_report::Submission;
use lavashell::renderer::DrawFailures;
use std::time::Duration;

fn failed_clock_reading() -> Result<Duration, ThreadCpuClockError> {
    let unreadable = u8::try_from(u16::MAX).map_err(ThreadCpuClockError::from);
    unreadable.map(|seconds| Duration::from_secs(u64::from(seconds)))
}

fn submitted(
    view_cpu_time: Result<Duration, ThreadCpuClockError>,
) -> Result<FrameReport, IdsExhausted> {
    Ok(FrameReport {
        surface: SurfaceIds::default().next_id()?,
        timing: FrameTime::default(),
        stage: FrameStage::Submitted,
        observed: Duration::ZERO,
        presentation_time: None,
        metrics: None,
        flags: None,
        submission: Some(Submission {
            view_cpu_time,
            render_cpu_time: Ok(Duration::from_nanos(7)),
            view: ViewStats::default(),
            render: RenderStats::default(),
            draw_failures: DrawFailures::default(),
            scene: None,
            gpu: None,
        }),
    })
}

#[test]
fn a_frame_whose_cpu_clock_failed_keeps_its_row_with_the_reading_absent() -> Result<(), IdsExhausted>
{
    let row = FrameRow::from(&submitted(failed_clock_reading())?);

    assert_eq!(row.view_cpu_ns, None);
    assert_eq!(row.render_cpu_ns, Some(7));
    assert_eq!(row.cpu_clock_failed, Some(1));
    Ok(())
}

#[test]
fn a_frame_whose_cpu_clock_read_logs_both_readings() -> Result<(), IdsExhausted> {
    let row = FrameRow::from(&submitted(Ok(Duration::from_nanos(3)))?);

    assert_eq!(row.view_cpu_ns, Some(3));
    assert_eq!(row.render_cpu_ns, Some(7));
    assert_eq!(row.cpu_clock_failed, Some(0));
    Ok(())
}
