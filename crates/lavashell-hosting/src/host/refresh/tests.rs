// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::prelude::constant;

fn frame_at(sequence: u64, ms: u64, refresh_ms: Option<u64>) -> FrameTime {
    let at = Duration::from_millis(ms);
    FrameTime {
        now: at,
        presentation: at,
        delta: Duration::ZERO,
        refresh: refresh_ms.map(Duration::from_millis),
        sequence,
    }
}

#[test]
fn variable_refresh_never_sends_frame_due_or_deadlines() -> Result<(), IdsExhausted> {
    let mut pacing = RefreshPacing::for_scene();
    assert!(!pacing.needs_frame(Duration::ZERO));
    assert_eq!(pacing.next_deadline(), None);
    assert_eq!(pacing.due_for_frame(frame_at(1, 16, Some(16)))?, None);
    assert_eq!(pacing.next_deadline(), None);
    assert_eq!(
        RefreshPacing::presented(
            RefreshTarget::Scene,
            None,
            Duration::from_millis(16),
            Some(Duration::from_millis(16)),
        ),
        Presented {
            target: RefreshTarget::Scene,
            sequence: None,
            at: MonotonicInstant(Duration::from_millis(16)),
            refresh: NonZeroDuration::new(Duration::from_millis(16)),
        }
    );
    Ok(())
}

#[test]
fn fixed_display_targets_next_refresh_and_stops_when_variable() -> Result<(), IdsExhausted> {
    let mut pacing = RefreshPacing::for_scene();
    pacing.set_refresh(RefreshConfig::Fixed(FixedRate::Display));
    assert!(pacing.needs_frame(Duration::ZERO));

    let first = pacing.due_for_frame(frame_at(10, 100, Some(16)))?;
    assert_eq!(
        first,
        Some(FrameDue {
            target: RefreshTarget::Scene,
            presentation: MonotonicInstant(Duration::from_millis(116)),
            refresh: NonZeroDuration::new(Duration::from_millis(16)),
            sequence: FrameSequence(0),
        })
    );
    assert!(pacing.needs_frame(Duration::from_millis(100)));
    assert_eq!(pacing.next_deadline(), None);

    let second = pacing.due_for_frame(frame_at(11, 116, Some(16)))?;
    assert_eq!(
        second,
        Some(FrameDue {
            target: RefreshTarget::Scene,
            presentation: MonotonicInstant(Duration::from_millis(132)),
            refresh: NonZeroDuration::new(Duration::from_millis(16)),
            sequence: FrameSequence(1),
        })
    );

    pacing.set_refresh(RefreshConfig::Variable);
    assert!(!pacing.needs_frame(Duration::from_millis(132)));
    assert_eq!(pacing.next_deadline(), None);
    assert_eq!(pacing.due_for_frame(frame_at(12, 132, Some(16)))?, None);
    Ok(())
}

#[test]
fn fixed_interval_nudges_only_when_due_and_targets_next_refresh() -> Result<(), IdsExhausted> {
    const INTERVAL: NonZeroDuration =
        constant!(match NonZeroDuration::new(Duration::from_millis(33)) {
            Some(duration) => Ok(duration),
            None => Err(()),
        });
    let mut pacing = RefreshPacing::for_scene();
    pacing.set_refresh(RefreshConfig::Fixed(FixedRate::Interval(INTERVAL)));
    assert!(pacing.needs_frame(Duration::ZERO));

    let first = pacing.due_for_frame(frame_at(1, 100, Some(16)))?;
    assert_eq!(
        first,
        Some(FrameDue {
            target: RefreshTarget::Scene,
            presentation: MonotonicInstant(Duration::from_millis(116)),
            refresh: Some(INTERVAL),
            sequence: FrameSequence(0),
        })
    );
    assert_eq!(pacing.next_deadline(), Some(Duration::from_millis(133)));
    assert!(!pacing.needs_frame(Duration::from_millis(132)));
    assert!(pacing.needs_frame(Duration::from_millis(133)));

    assert_eq!(pacing.due_for_frame(frame_at(2, 116, Some(16)))?, None);
    assert_eq!(pacing.due_for_frame(frame_at(3, 132, Some(16)))?, None);

    let second = pacing.due_for_frame(frame_at(4, 133, Some(16)))?;
    assert_eq!(
        second,
        Some(FrameDue {
            target: RefreshTarget::Scene,
            presentation: MonotonicInstant(Duration::from_millis(149)),
            refresh: Some(INTERVAL),
            sequence: FrameSequence(1),
        })
    );
    assert_eq!(pacing.next_deadline(), Some(Duration::from_millis(166)));

    let late = pacing.due_for_frame(frame_at(5, 240, Some(16)))?;
    assert_eq!(late.map(|due| due.sequence), Some(FrameSequence(2)));
    assert_eq!(pacing.next_deadline(), Some(Duration::from_millis(265)));
    assert_eq!(pacing.due_for_frame(frame_at(6, 256, Some(16)))?, None);

    pacing.set_refresh(RefreshConfig::Variable);
    assert!(!pacing.needs_frame(Duration::from_millis(300)));
    assert_eq!(pacing.next_deadline(), None);
    assert_eq!(pacing.due_for_frame(frame_at(7, 300, Some(16)))?, None);
    Ok(())
}
