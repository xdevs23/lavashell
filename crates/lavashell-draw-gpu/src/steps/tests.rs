// SPDX-License-Identifier: GPL-3.0-only
use super::{BlurJob, BlurPass};
use lavashell_draw::{BlurEdgeMode, PixelRange};
use lavashell_draw_shaders::BlurStep;

fn job(levels: usize) -> BlurJob {
    let read = PixelRange {
        columns: 4..14,
        rows: 2..9,
    };
    BlurJob {
        written: read.clone(),
        read,
        levels,
        edge: BlurEdgeMode::Clamp,
        radius: 3,
        kernel_at: 0,
    }
}

fn full_pass(step: BlurStep, size: [u32; 2]) -> BlurPass {
    BlurPass {
        step,
        size,
        written: PixelRange {
            columns: 0..size[0],
            rows: 0..size[1],
        },
    }
}

#[test]
fn a_blur_without_levels_convolves_the_read_size_only() {
    assert_eq!(
        job(0).pass_sequence(),
        [
            full_pass(BlurStep::ConvolveRows, [10, 7]),
            full_pass(BlurStep::ConvolveColumns, [10, 7]),
        ]
    );
}

#[test]
fn a_blur_downsamples_in_one_pass_per_level_and_upsamples_back_through_every_finer_size() {
    assert_eq!(
        job(2).pass_sequence(),
        [
            full_pass(BlurStep::Downsample, [5, 4]),
            full_pass(BlurStep::Downsample, [3, 2]),
            full_pass(BlurStep::ConvolveRows, [3, 2]),
            full_pass(BlurStep::ConvolveColumns, [3, 2]),
            full_pass(BlurStep::Upsample, [5, 4]),
            full_pass(BlurStep::Upsample, [10, 7]),
        ]
    );
}

#[test]
fn a_blur_clips_convolution_and_upsample_passes_to_written_grown_by_upsample_reach() {
    let job = BlurJob {
        read: PixelRange {
            columns: 0..100,
            rows: 0..100,
        },
        written: PixelRange {
            columns: 40..60,
            rows: 40..60,
        },
        levels: 2,
        edge: BlurEdgeMode::Clamp,
        radius: 2,
        kernel_at: 0,
    };
    assert_eq!(
        job.pass_sequence(),
        [
            full_pass(BlurStep::Downsample, [50, 50]),
            full_pass(BlurStep::Downsample, [25, 25]),
            BlurPass {
                step: BlurStep::ConvolveRows,
                size: [25, 25],
                written: PixelRange {
                    columns: 9..16,
                    rows: 7..18,
                },
            },
            BlurPass {
                step: BlurStep::ConvolveColumns,
                size: [25, 25],
                written: PixelRange {
                    columns: 9..16,
                    rows: 9..16,
                },
            },
            BlurPass {
                step: BlurStep::Upsample,
                size: [50, 50],
                written: PixelRange {
                    columns: 19..31,
                    rows: 19..31,
                },
            },
            BlurPass {
                step: BlurStep::Upsample,
                size: [100, 100],
                written: PixelRange {
                    columns: 40..60,
                    rows: 40..60,
                },
            },
        ]
    );
}
