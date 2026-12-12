// SPDX-License-Identifier: GPL-3.0-only
use super::recorder::{BlurDraw, ScratchSlot, StepRecorder};
use crate::error::{CountedValue, GpuDrawError};
use crate::pass_constants::{BlurSourceWindow, SampledWindow, UpsampledLayer, signed_coordinate};
use crate::pixel_ranges::covers_no_pixels;
use crate::scratch_size::ScratchShelves;
use crate::steps::{BlurJob, BlurPass};
use lavashell_draw::PixelRange;
use std::ops::Range;

fn shift_range(range: &PixelRange, origin: [u32; 2]) -> Result<PixelRange, GpuDrawError> {
    let shift = |span: &Range<u32>, by: u32| -> Result<Range<u32>, GpuDrawError> {
        let start = span.start.checked_add(by).ok_or(GpuDrawError::TooLarge {
            value: CountedValue::PixelCoordinate,
        })?;
        let end = span.end.checked_add(by).ok_or(GpuDrawError::TooLarge {
            value: CountedValue::PixelCoordinate,
        })?;
        Ok(start..end)
    };
    Ok(PixelRange {
        columns: shift(&range.columns, origin[0])?,
        rows: shift(&range.rows, origin[1])?,
    })
}

pub(super) struct BlurredBatch<View> {
    pub(super) view: View,
    pub(super) first: SampledWindow,
    pub(super) more: Vec<SampledWindow>,
}

pub(super) fn record_blur_batch<Recorder: StepRecorder>(
    recorder: &mut Recorder,
    view: Recorder::View,
    first: (&BlurJob, [i32; 4]),
    more: &[(&BlurJob, [i32; 4])],
    shelves: &ScratchShelves,
) -> Result<BlurredBatch<Recorder::View>, Recorder::Error> {
    let jobs: Vec<(&BlurJob, [i32; 4])> =
        std::iter::once(first).chain(more.iter().copied()).collect();
    let sequences: Vec<Vec<BlurPass>> = jobs.iter().map(|(job, _)| job.pass_sequence()).collect();
    let first_sources: Vec<BlurSourceWindow> = jobs
        .iter()
        .map(|(job, valid)| job.first_source(*valid))
        .collect::<Result<_, _>>()?;
    let mut windows = first_sources.clone();
    let mut final_origins = vec![[0, 0]; jobs.len()];
    let mut source = view;
    let pass_count = sequences[0].len();
    let slots = ScratchSlot::ALL.into_iter().cycle();
    for (pass_index, slot) in (0..pass_count).zip(slots) {
        let step = sequences[0][pass_index].step;
        let sizes: Vec<[u32; 2]> = sequences.iter().map(|seq| seq[pass_index].size).collect();
        let origins = shelves.origins(&sizes);
        let mut draws = Vec::with_capacity(jobs.len());
        for (index, ((job, _), origin)) in jobs.iter().zip(&origins).enumerate() {
            let pass = &sequences[index][pass_index];
            if !covers_no_pixels(&pass.written) {
                draws.push(BlurDraw {
                    written: shift_range(&pass.written, *origin)?,
                    destination_offset: [
                        signed_coordinate(origin[0])?,
                        signed_coordinate(origin[1])?,
                    ],
                    window: windows[index],
                    job,
                });
            }
        }
        recorder.ready_to_sample(&source)?;
        if !draws.is_empty() {
            recorder.blur_pass(step, &source, slot, &draws)?;
        }
        source = recorder.scratch_view(slot)?;
        for (index, origin) in origins.iter().enumerate() {
            let pass = &sequences[index][pass_index];
            let origin_i32 = [signed_coordinate(origin[0])?, signed_coordinate(origin[1])?];
            let shifted_written = shift_range(&pass.written, *origin)?;
            windows[index] = BlurSourceWindow::written_at(pass.size, origin_i32, &shifted_written)?;
            final_origins[index] = origin_i32;
        }
    }
    recorder.ready_to_sample(&source)?;
    let sampled = |index: usize| {
        let job = jobs[index].0;
        SampledWindow {
            offset: first_sources[index].window.offset,
            source_origin: final_origins[index],
            valid: windows[index].window.valid,
            upsample: job.final_upsample_scale().map(|scale| UpsampledLayer {
                scale,
                edge: job.edge,
                source_size: windows[index].size,
            }),
        }
    };
    Ok(BlurredBatch {
        view: source,
        first: sampled(0),
        more: (1..jobs.len()).map(sampled).collect(),
    })
}
