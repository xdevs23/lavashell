// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{FrameCpuTime, SubmissionTimes, ThreadCpuClockError, ThreadCpuStamp};

pub fn frame_cpu_time(
    [start, prepared, submitted, finished]: [Result<ThreadCpuStamp, ThreadCpuClockError>; 4],
) -> Result<FrameCpuTime, ThreadCpuClockError> {
    let (start, prepared, submitted) = (start?, prepared?, submitted?);
    Ok(FrameCpuTime {
        total: start.until(finished?),
        submission: Some(SubmissionTimes {
            prepare: start.until(prepared),
            record_and_submit: prepared.until(submitted),
        }),
    })
}
