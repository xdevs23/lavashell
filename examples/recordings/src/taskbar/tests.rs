// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::collections::BTreeSet;

#[test]
fn a_recording_shows_every_cue_in_at_least_one_frame() -> Result<(), Error> {
    let interval = constant!(FrameInterval::per_second(10));
    let (frames, _render_cpu_times_not_checked_here) =
        record_cues(interval, None, ThemeChoice::System)?;
    let shown: BTreeSet<_> = (frames.into_iter()).map(|(cue, _)| cue).collect();
    assert_eq!(shown, (0..CUES.len()).collect());
    Ok(())
}
