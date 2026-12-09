// SPDX-License-Identifier: GPL-3.0-only
use crate::steps::{BlurJob, Step};

fn grown_scratch_side(needed: u32, surface: u32) -> u32 {
    needed
        .checked_next_power_of_two()
        .map_or(surface, |side| side.min(surface))
}

#[must_use]
pub(crate) fn grown_scratch_size<Sampling>(
    steps: &[Step<Sampling>],
    held: [u32; 2],
    surface: [u32; 2],
) -> Option<[u32; 2]> {
    let needed = (steps.iter().flat_map(Step::blurs))
        .map(BlurJob::read_size)
        .reduce(|[most_width, most_height], [width, height]| {
            [most_width.max(width), most_height.max(height)]
        })?;
    if needed
        .iter()
        .zip(held)
        .all(|(needed, held)| *needed <= held)
    {
        return None;
    }
    Some([0, 1].map(|axis| grown_scratch_side(needed[axis].max(held[axis]), surface[axis])))
}
