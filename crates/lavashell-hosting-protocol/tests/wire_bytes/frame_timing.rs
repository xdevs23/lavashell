// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    HEAD, SIXTY_HERTZ_BYTES, TestError, frame, guest_bytes, host_bytes, payload, sixty_hertz,
};
use lavashell_hosting_protocol::{
    AttachmentIndex, FixedRate, FrameDue, FrameSequence, GuestMessage, HostMessage,
    MonotonicInstant, Present, PresentTiming, Presented, RefreshConfig, RefreshSetting,
    RefreshTarget, SurfaceId,
};
use lavashell_test_frame_streams::agree_in_memory;
use std::time::Duration;

const FIVE_SECONDS_AND_250_NANOSECONDS: MonotonicInstant = MonotonicInstant(Duration::new(5, 250));

const FIVE_SECONDS_AND_250_NANOSECONDS_BYTES: [u8; 3] = [5, 0xfa, 0x01];

#[test]
fn guest_refresh_settings_and_presents_of_the_first_version_keep_their_bytes()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let set_refresh =
        |target, refresh| GuestMessage::SetRefresh(RefreshSetting { target, refresh });
    let present = |buffer, ready, timing| {
        GuestMessage::Present(Present {
            surface: SurfaceId(7),
            buffer,
            ready,
            timing,
        })
    };
    let present_at_bytes = payload(&[&[0, 3, 7, 0, 0, 1], &FIVE_SECONDS_AND_250_NANOSECONDS_BYTES]);
    let cases = [
        (
            set_refresh(
                RefreshTarget::Scene,
                RefreshConfig::Fixed(FixedRate::Display),
            ),
            5,
            vec![0, 2, 0, 1, 0],
        ),
        (
            set_refresh(
                RefreshTarget::Surface(SurfaceId(7)),
                RefreshConfig::Variable,
            ),
            5,
            vec![0, 2, 1, 7, 0],
        ),
        (
            present(
                2,
                Some(AttachmentIndex(0)),
                PresentTiming::Due(FrameSequence(300)),
            ),
            9,
            vec![0, 3, 7, 2, 1, 0, 0, 0xac, 0x02],
        ),
        (
            present(0, None, PresentTiming::At(FIVE_SECONDS_AND_250_NANOSECONDS)),
            9,
            present_at_bytes,
        ),
        (
            present(1, None, PresentTiming::Now),
            6,
            vec![0, 3, 7, 1, 0, 2],
        ),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            guest_bytes(agreed, message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}

#[test]
fn host_frame_timing_of_the_first_version_keeps_its_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let frame_due = HostMessage::FrameDue(FrameDue {
        target: RefreshTarget::Surface(SurfaceId(7)),
        presentation: FIVE_SECONDS_AND_250_NANOSECONDS,
        refresh: Some(sixty_hertz()?),
        sequence: FrameSequence(300),
    });
    let frame_due_bytes = payload(&[
        &[6, 1, 7],
        &FIVE_SECONDS_AND_250_NANOSECONDS_BYTES,
        &[1],
        &SIXTY_HERTZ_BYTES,
        &[0xac, 0x02],
    ]);
    let presented_scene = HostMessage::Presented(Presented {
        target: RefreshTarget::Scene,
        sequence: None,
        at: MonotonicInstant(Duration::from_secs(1)),
        refresh: None,
    });
    let presented_surface = HostMessage::Presented(Presented {
        target: RefreshTarget::Surface(SurfaceId(7)),
        sequence: Some(FrameSequence(300)),
        at: FIVE_SECONDS_AND_250_NANOSECONDS,
        refresh: Some(sixty_hertz()?),
    });
    let presented_surface_bytes = payload(&[
        &[7, 1, 7, 1, 0xac, 0x02],
        &FIVE_SECONDS_AND_250_NANOSECONDS_BYTES,
        &[1],
        &SIXTY_HERTZ_BYTES,
    ]);
    let cases = [
        (frame_due, 14, frame_due_bytes),
        (presented_scene, 6, vec![7, 0, 0, 1, 0, 0]),
        (presented_surface, 15, presented_surface_bytes),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            host_bytes(agreed, &message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}
