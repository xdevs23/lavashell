// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod fixtures;

use fixtures::{facts_in, pointer_move_to, pull, viewport_of_width};
use lavashell_actor::{Closed, Merge, mailbox};
use lavashell_core::image::PixelFormat;
use lavashell_core::platform::ColorScheme;
use lavashell_core::units::NumberError;
use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    AccessibilityRevision, DrawnPicture, GuestList, GuestMessage, GuestOutgoing, HostMessage,
    ListRevision, PictureId, SceneRevision, SurfaceAnswer, SurfaceOutcome, SurfaceRefusal,
    SurfaceRequest, SurfaceSize,
};
use std::num::NonZeroU32;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Closed(#[from] Closed),
    #[error(transparent)]
    Number(#[from] NumberError),
}

fn take_after_pushing<Item: Merge>(
    items: impl IntoIterator<Item = Item>,
) -> Result<Vec<Item>, Closed> {
    let (sender, receiver) = mailbox();
    for item in items {
        sender.push(item)?;
    }
    receiver.take_arrived()
}

fn scene(revision: u64) -> GuestOutgoing {
    GuestOutgoing::List(ListRevision::Scene(SceneRevision(revision)))
}

fn accessibility(revision: u64) -> GuestOutgoing {
    GuestOutgoing::List(ListRevision::Accessibility(AccessibilityRevision(revision)))
}

fn cursor(cursor: Cursor) -> GuestOutgoing {
    GuestOutgoing::Message(GuestMessage::Cursor(cursor))
}

fn request_picture(picture: u64) -> GuestOutgoing {
    let side = NonZeroU32::MIN.saturating_add(63);
    GuestOutgoing::Message(GuestMessage::RequestPictureSurface(SurfaceRequest {
        picture: PictureId(picture),
        size: SurfaceSize {
            width: side,
            height: side,
        },
        format: PixelFormat::PremultipliedSrgbRgba8,
    }))
}

fn picture_drawn(picture: u64) -> GuestOutgoing {
    GuestOutgoing::Message(GuestMessage::PictureDrawn(DrawnPicture {
        picture: PictureId(picture),
        fence: None,
    }))
}

#[test]
fn host_state_updates_fold_into_the_latest_one_between_ordered_events() -> Result<(), TestError> {
    let taken = take_after_pushing([
        viewport_of_width(100.0)?,
        viewport_of_width(200.0)?,
        facts_in(ColorScheme::Light),
        facts_in(ColorScheme::Dark),
        pointer_move_to(1.0),
        pointer_move_to(2.0),
        viewport_of_width(300.0)?,
    ])?;
    assert_eq!(
        taken,
        [
            viewport_of_width(200.0)?,
            facts_in(ColorScheme::Dark),
            pointer_move_to(1.0),
            pointer_move_to(2.0),
            viewport_of_width(300.0)?,
        ]
    );
    Ok(())
}

#[test]
fn a_pending_pull_of_a_list_is_replaced_by_the_later_pull_of_that_list_and_keeps_its_demand()
-> Result<(), TestError> {
    let taken = take_after_pushing([
        pull(GuestList::Scene, 3),
        pull(GuestList::Accessibility, 40),
        pull(GuestList::Scene, 9),
        pointer_move_to(1.0),
        pull(GuestList::Scene, 6),
    ])?;
    assert_eq!(
        taken,
        [
            pull(GuestList::Accessibility, 40),
            pull(GuestList::Scene, 9),
            pointer_move_to(1.0),
            pull(GuestList::Scene, 6),
        ]
    );
    Ok(())
}

#[test]
fn host_state_updates_pass_a_closed_intake_while_ordered_events_wait_for_it()
-> Result<(), TestError> {
    let passes = [
        viewport_of_width(100.0)?,
        facts_in(ColorScheme::Dark),
        pull(GuestList::Scene, 1),
        pointer_move_to(1.0),
        HostMessage::PictureSurface(SurfaceAnswer {
            picture: PictureId(7),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::OutOfDeviceMemory),
        }),
    ]
    .map(|message| message.passes_closed_intake());
    assert_eq!(passes, [true, true, true, false, false]);
    Ok(())
}

#[test]
fn guest_list_revisions_and_state_fold_into_the_latest_while_picture_messages_stay_ordered()
-> Result<(), Closed> {
    let taken = take_after_pushing([
        scene(1),
        cursor(Cursor::Text),
        scene(2),
        request_picture(7),
        picture_drawn(7),
        scene(3),
        accessibility(1),
        accessibility(2),
        cursor(Cursor::Text),
        cursor(Cursor::Pointer),
    ])?;
    assert_eq!(
        taken,
        [
            cursor(Cursor::Text),
            scene(2),
            request_picture(7),
            picture_drawn(7),
            scene(3),
            accessibility(2),
            cursor(Cursor::Pointer),
        ]
    );
    Ok(())
}

#[test]
fn guest_list_revisions_pass_a_closed_intake_while_picture_messages_wait_for_it() {
    let passes = [
        scene(1),
        accessibility(1),
        cursor(Cursor::Text),
        request_picture(7),
        GuestOutgoing::Message(GuestMessage::ReleasePicture(PictureId(7))),
    ]
    .map(|outgoing| outgoing.passes_closed_intake());
    assert_eq!(passes, [true, true, true, false, false]);
}
