// SPDX-License-Identifier: GPL-3.0-only
use super::{
    APP_ID, DetachCause, PADDING, RawGuest, SIXTY_HERTZ, TestError, TestResult, click,
    connect_raw_guest, fill_solid_texel, host_app, insert_leaf_and_show, is_blue, is_green,
    is_neutral, is_red, is_yellow, non_zero_u8, play_vulkan, rgb_pixels, spawn_guest, surface_size,
};
use lavashell_core::geometry::Point;
use lavashell_core::prelude::Density;
use lavashell_core::units::Dp;
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    GuestMessage, HostMessage, MonotonicInstant, Present, PresentTiming, Primaries, RefreshConfig,
    RefreshTarget, RgbFormat, SurfaceAccess, SurfaceId, SurfaceRequest, Transfer,
};
use lavashell_test_fixtures::child_test::running_as_child;
use lavashell_test_platform::HostScript;
use std::time::Duration;

const SCHEDULED_AT: Duration = Duration::from_millis(120);

fn cpu_rgba8_request(surface: SurfaceId, buffers: u8) -> Result<SurfaceRequest, TestError> {
    Ok(SurfaceRequest {
        surface,
        size: surface_size(16, 16)?,
        pixels: rgb_pixels(RgbFormat::Rgba8),
        primaries: Primaries::Srgb,
        transfer: Transfer::Srgb,
        access: SurfaceAccess::Cpu,
        buffers: non_zero_u8(buffers)?,
        refresh: RefreshConfig::Variable,
    })
}

fn read_until_click_recording_presented(
    guest: &mut RawGuest,
    expected: SurfaceId,
    forbidden: Option<SurfaceId>,
) -> Result<Vec<MonotonicInstant>, TestError> {
    let mut presented_at = Vec::new();
    loop {
        let attached = guest.reader.read()?.ok_or(TestError::HostClosedEarly)?;
        match attached.read {
            HostMessage::Presented(presented)
                if presented.target == RefreshTarget::Surface(expected) =>
            {
                assert_eq!(presented.sequence, None);
                presented_at.push(presented.at);
            }
            HostMessage::Presented(presented)
                if forbidden
                    .is_some_and(|surface| presented.target == RefreshTarget::Surface(surface)) =>
            {
                return Err(TestError::UnexpectedSurfacePresented);
            }
            HostMessage::Input(forwarded) if matches!(forwarded.event, InputEvent::Release(_)) => {
                return Ok(presented_at);
            }
            _ => {}
        }
    }
}

fn run_scheduled_present_guest() -> TestResult {
    let mut guest = connect_raw_guest()?;
    let surface = SurfaceId(40);
    let handed = guest.request_handed_buffers(cpu_rgba8_request(surface, 2)?)?;
    fill_solid_texel(&handed.buffers[0], 16, 16, &[0, 255, 0, 255])?;
    guest.send(
        GuestMessage::Present(Present {
            surface,
            buffer: 0,
            ready: None,
            timing: PresentTiming::At(MonotonicInstant(SCHEDULED_AT)),
        }),
        &[],
    )?;
    guest.send_scene(1, insert_leaf_and_show(1, 0, surface, 0.0, 0.0)?)?;

    let presented_at = read_until_click_recording_presented(&mut guest, surface, None)?;
    assert_ne!(presented_at, Vec::new());
    assert!(presented_at.iter().all(|instant| instant.0 >= SCHEDULED_AT));

    fill_solid_texel(&handed.buffers[1], 16, 16, &[0, 0, 255, 255])?;
    guest.send(
        GuestMessage::Present(Present {
            surface,
            buffer: 1,
            ready: None,
            timing: PresentTiming::Now,
        }),
        &[],
    )?;
    guest.wait_until_closed()
}

#[test]
fn future_present_timing_at_waits_until_virtual_clock_reaches_target_before_showing_and_presenting()
-> TestResult {
    if running_as_child() {
        return run_scheduled_present_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket)?;
    let pad = 20_u32;
    let sample = (pad + 8, pad + 8);
    let poke = Point::new(PADDING + Dp::new(80.0), PADDING + Dp::new(50.0));
    let script = HostScript::new(Density::ONE).record_until_shown(
        APP_ID,
        &host.wakes,
        SIXTY_HERTZ,
        move |frame| is_green(frame, sample.0, sample.1),
    );
    let script = click(script, poke, 1)?.record_until_shown(
        APP_ID,
        &host.wakes,
        SIXTY_HERTZ,
        move |frame| is_blue(frame, sample.0, sample.1),
    );
    let frames = play_vulkan(host.app, script)?;

    let mut saw_frame_before_target = false;
    let mut saw_green_at_or_after_target = false;
    for frame in frames.of_window(APP_ID) {
        let pixels = frame.decode()?;
        if frame.time.presentation < SCHEDULED_AT {
            saw_frame_before_target = true;
            assert!(is_neutral(&pixels, sample.0, sample.1));
        } else if is_green(&pixels, sample.0, sample.1) {
            saw_green_at_or_after_target = true;
        }
    }
    assert!(saw_frame_before_target);
    assert!(saw_green_at_or_after_target);
    assert_eq!(detaches.causes(), Vec::<DetachCause>::new());
    Ok(guest.finish()?)
}

fn run_unplaced_surface_guest() -> TestResult {
    let mut guest = connect_raw_guest()?;
    let placed = SurfaceId(41);
    let unplaced = SurfaceId(42);
    let handed_placed = guest.request_handed_buffers(cpu_rgba8_request(placed, 1)?)?;
    let handed_unplaced = guest.request_handed_buffers(cpu_rgba8_request(unplaced, 2)?)?;

    fill_solid_texel(&handed_unplaced.buffers[0], 16, 16, &[255, 0, 0, 255])?;
    guest.send(
        GuestMessage::Present(Present {
            surface: unplaced,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Now,
        }),
        &[],
    )?;
    fill_solid_texel(&handed_placed.buffers[0], 16, 16, &[255, 255, 0, 255])?;
    guest.send(
        GuestMessage::Present(Present {
            surface: placed,
            buffer: 0,
            ready: None,
            timing: PresentTiming::Now,
        }),
        &[],
    )?;
    guest.send_scene(1, insert_leaf_and_show(1, 0, placed, 0.0, 0.0)?)?;

    let placed_presented =
        read_until_click_recording_presented(&mut guest, placed, Some(unplaced))?;
    assert_ne!(placed_presented, Vec::new());

    let mut both = insert_leaf_and_show(1, 0, placed, 0.0, 0.0)?;
    both.extend(insert_leaf_and_show(2, 1, unplaced, 30.0, 0.0)?);
    guest.send_scene(2, both)?;

    let unplaced_presented = read_until_click_recording_presented(&mut guest, unplaced, None)?;
    assert_ne!(unplaced_presented, Vec::new());

    fill_solid_texel(&handed_unplaced.buffers[1], 16, 16, &[0, 255, 0, 255])?;
    guest.send(
        GuestMessage::Present(Present {
            surface: unplaced,
            buffer: 1,
            ready: None,
            timing: PresentTiming::Now,
        }),
        &[],
    )?;
    guest.wait_until_closed()
}

#[test]
fn unplaced_surface_does_not_emit_presented_until_placed_and_framed() -> TestResult {
    if running_as_child() {
        return run_unplaced_surface_guest();
    }
    let (guest, socket) = spawn_guest()?;
    let (host, detaches) = host_app(socket)?;
    let pad = 20_u32;
    let p_placed = (pad + 8, pad + 8);
    let p_unplaced = (pad + 38, pad + 8);
    let poke = Point::new(PADDING + Dp::new(80.0), PADDING + Dp::new(50.0));
    let script = HostScript::new(Density::ONE).record_until_shown(
        APP_ID,
        &host.wakes,
        SIXTY_HERTZ,
        move |frame| {
            is_yellow(frame, p_placed.0, p_placed.1)
                && is_neutral(frame, p_unplaced.0, p_unplaced.1)
        },
    );
    let script = click(script, poke, 1)?.record_until_shown(
        APP_ID,
        &host.wakes,
        SIXTY_HERTZ,
        move |frame| is_red(frame, p_unplaced.0, p_unplaced.1),
    );
    let script = click(script, poke, 2)?.record_until_shown(
        APP_ID,
        &host.wakes,
        SIXTY_HERTZ,
        move |frame| is_green(frame, p_unplaced.0, p_unplaced.1),
    );
    let frames = play_vulkan(host.app, script)?;
    assert!(frames.of_window(APP_ID).next().is_some());
    assert_eq!(detaches.causes(), Vec::<DetachCause>::new());
    Ok(guest.finish()?)
}
