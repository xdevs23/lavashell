// SPDX-License-Identifier: GPL-3.0-only
use super::{
    MAIN_SCREEN, create, create_on, display, first_surface, reports, second_surface, shown, window,
};
use crate::display_frame_requests::{NextFrameCallback, display_frame_requests};
use crate::host::added_screens::AddedScreens;
use crate::host::window_timing::WindowTiming;
use crate::native_window::Presentation;
use crate::tests::TestError;
use crate::tests::simulated::{DisplaySurface, SIDE};
use crate::tests::simulated::{HostMessage, HostState, HostWindow, NativeWindow, ScreenMessage};
use lavashell_actor::{Merge, MergeEffect, mailbox};
use lavashell_core::geometry::{ScaledViewport, Viewport};
use lavashell_core::prelude::{Density, FrameTime, PixelScale};
use lavashell_core::surface::{SurfaceId, SurfaceState};
use lavashell_platform::{
    OutputId, PlatformRequest, PresentFrame, SurfaceAttachment, SurfaceControl,
};
use std::collections::BTreeSet;
use std::sync::Arc;

enum Attachment {
    Attached(SurfaceId, NativeWindow),
    Detached,
}

impl Merge for Attachment {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}

fn present(control: &mut NativeWindow) {
    let state = SurfaceState::default();
    control.before_present(&PresentFrame {
        time: FrameTime::default(),
        scaled_viewport: ScaledViewport {
            viewport: Viewport::default(),
            scale: PixelScale::SQUARE,
        },
        present_at: None,
        state: &state,
    });
}

#[test]
fn a_display_frame_requested_by_a_surface_without_its_window_makes_nothing_ready()
-> Result<(), TestError> {
    let mut host = shown()?;
    let _retired = host.destroyed()?;
    let _window_lost = host.sent()?;
    host.handle(HostMessage::DisplayFrame(BTreeSet::from(
        [first_surface()?],
    )))?;
    assert_eq!(host.sent()?, []);
    Ok(())
}

#[test]
fn a_display_frame_requested_by_no_shown_surface_makes_nothing_ready() -> Result<(), TestError> {
    let mut host = shown()?;
    host.handle(HostMessage::DisplayFrame(BTreeSet::from([
        second_surface()?
    ])))?;
    host.handle(HostMessage::DisplayFrame(BTreeSet::new()))?;
    assert_eq!(host.sent()?, []);
    Ok(())
}

#[test]
fn only_the_window_on_the_main_screen_requests_display_frames_and_only_as_it_presents()
-> Result<(), TestError> {
    let (requests, mut requested) =
        display_frame_requests().map_err(TestError::CreateRequestEvent)?;
    let (mut reports, _sent, _kept) = reports();
    let (attached, attachments) = mailbox();
    reports.renderer =
        attached.outlet(
            |attachment: SurfaceAttachment<NativeWindow, _>| match attachment {
                SurfaceAttachment::Attach(attach) => {
                    Attachment::Attached(attach.surface, attach.control)
                }
                SurfaceAttachment::Control { message, .. } => match message {},
                SurfaceAttachment::Detach(_) => Attachment::Detached,
            },
        );
    let (pushed, received) = mailbox();
    let added = AddedScreens::new(display(Density::ONE));
    let car: OutputId =
        (added.add(display(Density::ONE))).map_err(crate::host::AospHostError::NumberScreen)?;
    let timing = WindowTiming {
        presentation: Presentation::AtOnce,
        display_frames: Some(requests),
    };
    let mut state = HostState::new(timing, added, Arc::default(), || {});
    state.screens.admit_added(&reports);
    for output in [MAIN_SCREEN, car] {
        let window = HostWindow::display_timed(window(&DisplaySurface::new(SIDE, SIDE)));
        let created = HostMessage::Screen(output, ScreenMessage::SurfaceCreated(window));
        let _requests_open = state.handle(created, &received, &reports)?;
    }
    pushed.push(PlatformRequest::Surface(create(first_surface()?)))?;
    pushed.push(PlatformRequest::Surface(create_on(second_surface()?, car)))?;
    let _requests_open = state.handle(HostMessage::Requests, &received, &reports)?;
    let mut controls: Vec<(SurfaceId, NativeWindow)> = (attachments.take_arrived()?.into_iter())
        .filter_map(|attachment| match attachment {
            Attachment::Attached(surface, control) => Some((surface, control)),
            Attachment::Detached => None,
        })
        .collect();
    assert_eq!(
        (controls.iter())
            .map(|(surface, _)| *surface)
            .collect::<Vec<_>>(),
        [first_surface()?, second_surface()?]
    );
    assert_eq!(
        requested
            .take_woken()
            .map_err(TestError::ReadRequestEvent)?,
        NextFrameCallback::Unneeded
    );
    for (_surface, control) in &mut controls {
        present(control);
    }
    assert_eq!(
        requested
            .take_woken()
            .map_err(TestError::ReadRequestEvent)?,
        NextFrameCallback::Post
    );
    assert_eq!(requested.take_due(), BTreeSet::from([first_surface()?]));
    Ok(())
}
