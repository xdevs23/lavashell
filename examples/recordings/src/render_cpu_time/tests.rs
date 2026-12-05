// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::Error;
use crate::frame_recorder::record;
use lavashell::prelude::*;
use lavashell_draw::OutputColorSpace;
use lavashell_ids::IdsExhausted;
use lavashell_test_fixtures::issued_surface_id;
use lavashell_test_platform::{FrameInterval, HostScript};

const READBACK: Duration = Duration::from_micros(250);

fn growing_bar() -> Result<App, Error> {
    let tween = Tween::new(Duration::from_millis(100))
        .easing(Easing::Linear)
        .preserve_velocity(false);
    let mut app = App::new().facts(lavashell_test_fixtures::facts());
    app.window(
        Window::new("test", "test.render-cpu-time").size(100.dp(), 100.dp()),
        move |ui| match ui.animate_presence("width", 100.dp(), 0.dp(), tween) {
            Ok(width) => ui.spacer(width.get(), 100.dp(), Modifier::new()),
            Err(error) => ui.fail(error),
        },
    )
    .map_err(lavashell_example_support::Error::Setup)?;
    Ok(app)
}

fn frame(sequence: u64, without_readback: Duration) -> Result<RecordedFrame, IdsExhausted> {
    Ok(RecordedFrame {
        surface: issued_surface_id(1)?,
        time: FrameTime {
            sequence,
            ..FrameTime::default()
        },
        png: Vec::new(),
        color_space: OutputColorSpace::SrgbRgba8,
        render_cpu: RenderCpuTime {
            total: without_readback + READBACK,
            readback: READBACK,
        },
    })
}

fn printed(frames: &[RecordedFrame]) -> String {
    RenderCpuTimes::of(frames, FrameTiming::Off)
        .labelled("test")
        .to_string()
}

#[test]
fn the_render_thread_spends_cpu_time_on_every_recorded_frame() -> Result<(), Error> {
    let every = constant!(FrameInterval::per_second(40));
    let script = (HostScript::new(Density::ONE).record_until_rest(every)).record_until_rest(every);
    let (frames, times) = record(growing_bar()?, script)?;
    let recorded: Vec<_> = (frames.frames().iter())
        .map(|frame| (frame.surface, frame.time.sequence))
        .collect();
    let counted: Vec<_> = (times.frames.iter())
        .map(|frame| (frame.surface, frame.sequence))
        .collect();
    assert_eq!(recorded.len(), 6);
    assert_eq!(recorded[5], recorded[4]);
    assert_eq!(counted, recorded[..5]);
    assert!(
        (frames.frames().iter()).all(|frame| frame.render_cpu.readback < frame.render_cpu.total)
    );
    Ok(())
}

#[test]
fn the_summary_gives_the_median_and_the_10th_and_90th_percentile_without_readback()
-> Result<(), IdsExhausted> {
    let frames = (1..=10)
        .rev()
        .map(|sequence| frame(sequence, Duration::from_millis(sequence)))
        .collect::<Result<Vec<_>, _>>()?;
    let printed = printed(&frames);
    assert_eq!(
        printed.lines().next(),
        Some(
            "test: surface 1, sequence 10: the render thread spent 10250 µs of CPU time, 250 µs of it reading back pixels"
        )
    );
    assert_eq!(
        printed.lines().last(),
        Some(
            "test: CPU time the render thread spent per recorded frame, without readback: median 5000 µs, 10th percentile 1000 µs, 90th percentile 9000 µs (GPU timing off)"
        )
    );
    Ok(())
}

#[test]
fn the_summary_of_one_frame_gives_its_time_for_every_percentile() -> Result<(), IdsExhausted> {
    let printed = printed(&[frame(1, Duration::from_millis(3))?]);
    assert_eq!(
        printed.lines().last(),
        Some(
            "test: CPU time the render thread spent per recorded frame, without readback: median 3000 µs, 10th percentile 3000 µs, 90th percentile 3000 µs (GPU timing off)"
        )
    );
    Ok(())
}

#[test]
fn a_recording_without_frames_says_so_in_its_summary() {
    assert_eq!(
        printed(&[]),
        "test: the recording has no recorded frames (GPU timing off)\n"
    );
}
