// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurJob, BlurPass};
use lavashell_draw::{BlurEdgeMode, PixelRange};
use lavashell_draw_shaders::BlurStep;

fn job(levels: usize) -> BlurJob {
    BlurJob {
        read: PixelRange {
            columns: 4..14,
            rows: 2..9,
        },
        levels,
        edge: BlurEdgeMode::Clamp,
        radius: 3,
        kernel_at: 0,
    }
}

const fn pass(step: BlurStep, size: [u32; 2]) -> BlurPass {
    BlurPass { step, size }
}

#[test]
fn a_blur_without_levels_convolves_the_read_size_only() {
    assert_eq!(
        job(0).pass_sequence(),
        [
            pass(BlurStep::ConvolveRows, [10, 7]),
            pass(BlurStep::ConvolveColumns, [10, 7]),
        ]
    );
}

#[test]
fn a_blur_halves_rows_then_columns_per_level_and_upsamples_back_through_every_finer_size() {
    assert_eq!(
        job(2).pass_sequence(),
        [
            pass(BlurStep::DownsampleRows, [5, 7]),
            pass(BlurStep::DownsampleColumns, [5, 4]),
            pass(BlurStep::DownsampleRows, [3, 4]),
            pass(BlurStep::DownsampleColumns, [3, 2]),
            pass(BlurStep::ConvolveRows, [3, 2]),
            pass(BlurStep::ConvolveColumns, [3, 2]),
            pass(BlurStep::Upsample, [5, 4]),
            pass(BlurStep::Upsample, [10, 7]),
        ]
    );
}
