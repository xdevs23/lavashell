// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_core::accessibility::{
    AccessibleNode, AccessibleState, AccessibleText, AccessibleTextRun, ActionKinds, LiveRegion,
    Relations, Role,
};
use lavashell_core::geometry::{Color, Insets, PixelSize, Point, Rect, Size};
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::tree::{Change, Content, Packet, SceneNodeId, Slot, SlotChange};
use lavashell_core::scene::{Affine, DrawCommand};
use lavashell_core::shape::{Corners, RoundedRect};
use lavashell_core::ui::NodeId;
use lavashell_core::units::{Density, Dp};
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityHead, AccessibilityRevision, BaseNotFinished,
    FieldsDecodeError, FrameReader, FrameWriteError, FrameWriter, GuestToHost, HandshakeError,
    HostMessage, HostToGuest, ListFlow, MessageReadError, MessageReader, MessageWriter,
    NumberDomain, PictureId, RefusedNumber, SceneElement, SceneHead, SceneRevision, UpdateBase,
    WireRefusal,
};
use lavashell_test_frame_streams::{
    MessagePart, ReceivedGuestRead, ReceivedList, agree_in_memory, encode, receive_guest_reads,
    receive_host_messages, write_stream,
};
use serde::Serialize;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Encode(#[from] postcard::Error),
    #[error(transparent)]
    Packet(#[from] UnbalancedRestore),
    #[error(transparent)]
    SceneBase(#[from] BaseNotFinished<SceneRevision>),
    #[error(transparent)]
    AccessibilityBase(#[from] BaseNotFinished<AccessibilityRevision>),
}

const MESSAGE: u8 = 0;
const SCENE_LIST: u8 = 1;
const ACCESSIBILITY_LIST: u8 = 2;
const OPENS: u8 = 0;
const REQUEST_PICTURE_SURFACE: u8 = 0;
const PREFERRED_SIZE: u8 = 6;
const SHOW_PICTURE: u8 = 1;
const VIEWPORT: u8 = 0;
const PREMULTIPLIED_SRGB_RGBA8: u8 = 1;

const NOT_FINITE: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

const PLACEHOLDER_RECT: [f64; 4] = [1.25, 2.5, 3.75, 5.0];

const MALFORMED_RECTS: [[f64; 4]; 4] = [
    [0.0, 0.0, -1.0, 1.0],
    [0.0, 0.0, 1.0, -1.0],
    [f64::MAX, 0.0, f64::MAX, 1.0],
    [0.0, f64::MAX, 1.0, f64::MAX],
];

fn head(fields: &impl Serialize) -> Result<Vec<u8>, postcard::Error> {
    write_stream(&[MessagePart::Head(fields)])
}

fn batch_of_one(
    head: &impl Serialize,
    element: &impl Serialize,
) -> Result<Vec<u8>, postcard::Error> {
    Ok([
        write_stream(&[MessagePart::Head(head)])?,
        write_stream(&[MessagePart::Element(element), MessagePart::End])?,
    ]
    .concat())
}

fn rect_of([x, y, width, height]: [f64; 4]) -> Rect {
    Rect::new(Dp::new(x), Dp::new(y), Dp::new(width), Dp::new(height))
}

fn rect_bytes(numbers: [f64; 4]) -> Vec<u8> {
    numbers.into_iter().flat_map(f64::to_le_bytes).collect()
}

fn with_placeholder_rect_replaced(stream: &[u8], numbers: [f64; 4]) -> Vec<u8> {
    let placeholder = rect_bytes(PLACEHOLDER_RECT);
    let starts: Vec<usize> = (stream.windows(placeholder.len()).enumerate())
        .filter(|(_, window)| *window == placeholder.as_slice())
        .map(|(start, _)| start)
        .collect();
    assert_eq!(starts.len(), 1, "the placeholder rect appears once");
    let (before, placeholder_and_after) = stream.split_at(starts[0]);
    let after = &placeholder_and_after[placeholder.len()..];
    [before, &rect_bytes(numbers), after].concat()
}

fn scene_head() -> SceneHead {
    SceneHead {
        revision: SceneRevision(1),
        base: UpdateBase::Empty,
    }
}

fn accessibility_head() -> AccessibilityHead {
    AccessibilityHead {
        revision: AccessibilityRevision(1),
        base: UpdateBase::Empty,
        root: NodeId::ROOT,
        focus: None,
    }
}

fn unit_rect() -> Rect {
    Rect::new(Dp::new(0.0), Dp::new(0.0), Dp::new(1.0), Dp::new(1.0))
}

fn point(x: f64, y: f64) -> Point {
    Point::new(Dp::new(x), Dp::new(y))
}

fn not_finite(number: f64) -> WireRefusal {
    WireRefusal::NumberOutside {
        number: RefusedNumber(number),
        domain: NumberDomain::Finite,
    }
}

fn refused(refusal: WireRefusal) -> MessageReadError {
    MessageReadError::Fields(FieldsDecodeError::Refused(refusal))
}

fn guest_failure(stream: &[u8]) -> Result<Option<MessageReadError>, TestError> {
    let agreed = agree_in_memory()?;
    let mut reader = MessageReader::<_, GuestToHost>::new(FrameReader::new(stream), agreed);
    Ok(receive_guest_reads(&mut reader).failure)
}

fn host_failure(stream: &[u8]) -> Result<Option<MessageReadError>, TestError> {
    let agreed = agree_in_memory()?;
    let mut reader = MessageReader::<_, HostToGuest>::new(FrameReader::new(stream), agreed);
    Ok(receive_host_messages(&mut reader).failure)
}

fn assert_fails_to_decode(failure: Option<&MessageReadError>, value: &str) {
    assert!(
        matches!(
            failure,
            Some(MessageReadError::Fields(FieldsDecodeError::Decode(_)))
        ),
        "{value} decodes: {failure:?}"
    );
}

fn scene_element_failure(element: &SceneElement) -> Result<Option<MessageReadError>, TestError> {
    scene_failure(&scene_frames(element)?)
}

fn scene_frames(element: &impl Serialize) -> Result<Vec<u8>, postcard::Error> {
    batch_of_one(&(SCENE_LIST, OPENS, scene_head()), element)
}

fn scene_failure(stream: &[u8]) -> Result<Option<MessageReadError>, TestError> {
    let agreed = agree_in_memory()?;
    let mut reader = MessageReader::<_, GuestToHost>::new(FrameReader::new(stream), agreed);
    let received = receive_guest_reads(&mut reader);
    assert_eq!(
        received.items.first(),
        Some(&ReceivedGuestRead::Scene(
            ReceivedList::Opened(scene_head())
        ))
    );
    Ok(received.failure)
}

fn scene_element_refusal(element: SceneElement) -> Result<Option<WireRefusal>, TestError> {
    Ok(match scene_element_written(element)? {
        Err(FrameWriteError::Refused(refusal)) => Some(refusal),
        _ => None,
    })
}

fn scene_element_written(element: SceneElement) -> Result<Result<(), FrameWriteError>, TestError> {
    let agreed = agree_in_memory()?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    let mut flow = ListFlow::scene();
    flow.pull(1);
    flow.replace(scene_head(), [element].into_iter())?;
    let written = flow.write_to(&mut writer);
    drop(writer);
    assert_eq!(stream, []);
    Ok(written)
}

fn accessibility_change_written(
    change: AccessibilityChange,
) -> Result<Result<(), FrameWriteError>, TestError> {
    let agreed = agree_in_memory()?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    let mut flow = ListFlow::accessibility();
    flow.pull(1);
    flow.replace(accessibility_head(), [change].into_iter())?;
    let written = flow.write_to(&mut writer);
    drop(writer);
    assert_eq!(stream, []);
    Ok(written)
}

fn accessibility_frames(change: &AccessibilityChange) -> Result<Vec<u8>, postcard::Error> {
    batch_of_one(&(ACCESSIBILITY_LIST, OPENS, accessibility_head()), change)
}

fn group_with(slot: SlotChange) -> SceneElement {
    SceneElement::Change(Change::SetSlot {
        id: SceneNodeId(1),
        slot,
    })
}

fn leaf_drawing(command: DrawCommand) -> Result<SceneElement, UnbalancedRestore> {
    Ok(SceneElement::Change(Change::SetContent {
        id: SceneNodeId(1),
        content: Content::Packet(Packet::new(Arc::from([command]))?),
    }))
}

fn rounded(corners: Corners) -> RoundedRect {
    RoundedRect::new(unit_rect(), corners)
}

#[test]
fn a_preferred_size_that_is_negative_or_not_finite_fails_to_decode() -> Result<(), TestError> {
    for length in NOT_FINITE {
        for size in [
            Size::new(Dp::new(length), Dp::new(1.0)),
            Size::new(Dp::new(1.0), Dp::new(length)),
        ] {
            let stream = head(&(MESSAGE, PREFERRED_SIZE, size))?;
            assert_eq!(guest_failure(&stream)?, Some(refused(not_finite(length))));
        }
    }
    let negative = head(&(
        MESSAGE,
        PREFERRED_SIZE,
        Size::new(Dp::new(-1.0), Dp::new(1.0)),
    ))?;
    assert_fails_to_decode(guest_failure(&negative)?.as_ref(), "a negative width");
    let empty = head(&(
        MESSAGE,
        PREFERRED_SIZE,
        Size::new(Dp::new(0.0), Dp::new(0.0)),
    ))?;
    assert_eq!(guest_failure(&empty)?, None);
    Ok(())
}

#[test]
fn a_picture_placed_at_a_rect_that_is_not_finite_of_negative_size_or_past_the_largest_number_fails_to_decode()
-> Result<(), TestError> {
    let unit = [0.0, 0.0, 1.0, 1.0];
    for number in NOT_FINITE {
        for rect in [[number, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, number]] {
            for (destination, frame) in [(rect, unit), (unit, rect)] {
                let element = (
                    SHOW_PICTURE,
                    SceneNodeId(3),
                    PictureId(7),
                    destination,
                    frame,
                );
                let stream = scene_frames(&element)?;
                assert_eq!(guest_failure(&stream)?, Some(refused(not_finite(number))));
            }
        }
    }
    for rect in MALFORMED_RECTS {
        let element = (SHOW_PICTURE, SceneNodeId(3), PictureId(7), rect, unit);
        let stream = scene_frames(&element)?;
        assert_fails_to_decode(guest_failure(&stream)?.as_ref(), &format!("{rect:?}"));
    }
    Ok(())
}

#[test]
fn a_viewport_whose_size_or_insets_are_negative_or_not_finite_fails_to_decode()
-> Result<(), TestError> {
    let size = Size::new(Dp::new(360.0), Dp::new(240.0));
    for number in NOT_FINITE {
        let length = Dp::new(number);
        let viewports = [
            (Size::new(length, Dp::new(240.0)), Insets::default()),
            (
                size,
                Insets {
                    left: length,
                    ..Insets::default()
                },
            ),
        ];
        for (size, insets) in viewports {
            let stream = head(&(VIEWPORT, size, Density::ONE, insets))?;
            assert_eq!(host_failure(&stream)?, Some(refused(not_finite(number))));
        }
    }
    let negative = Insets {
        top: Dp::new(-1.0),
        ..Insets::default()
    };
    let stream = head(&(VIEWPORT, size, Density::ONE, negative))?;
    assert_fails_to_decode(host_failure(&stream)?.as_ref(), "a negative inset");
    Ok(())
}

#[test]
fn an_input_event_at_or_moving_by_a_number_that_is_not_finite_fails_to_decode()
-> Result<(), TestError> {
    for number in NOT_FINITE {
        let events = [
            InputEvent::Move(point(number, 1.0)),
            InputEvent::Press(point(1.0, number)),
            InputEvent::Release(point(number, number)),
            InputEvent::Context(point(number, 0.0)),
            InputEvent::Scroll {
                at: point(number, 0.0),
                delta: point(0.0, 1.0),
            },
            InputEvent::Scroll {
                at: point(0.0, 0.0),
                delta: point(0.0, number),
            },
        ];
        for event in events {
            let message = HostMessage::Input(event);
            let stream = head(&message)?;
            assert_eq!(
                host_failure(&stream)?,
                Some(refused(not_finite(number))),
                "{message:?}"
            );
        }
    }
    let finite = head(&HostMessage::Input(InputEvent::Move(point(-3.0, 4.0))))?;
    assert_eq!(host_failure(&finite)?, None);
    Ok(())
}

fn button_at(bounds: Rect, visible_bounds: Option<Rect>) -> AccessibleNode {
    AccessibleNode {
        id: NodeId(2),
        role: Role::Button,
        heading_level: None,
        name: None,
        description: None,
        value: None,
        bounds,
        visible_bounds,
        children: Vec::new(),
        state: AccessibleState::default(),
        actions: ActionKinds::default(),
        relations: Relations::default(),
        live: LiveRegion::default(),
        range: None,
        collection: None,
        item: None,
        text: None,
    }
}

fn nodes_with_rect(rect: Rect) -> [AccessibilityChange; 3] {
    let mut labelled = button_at(unit_rect(), None);
    labelled.text = Some(AccessibleText {
        value: "a".to_owned(),
        runs: vec![AccessibleTextRun {
            text: "a".to_owned(),
            character_bounds: vec![rect],
            ..AccessibleTextRun::default()
        }],
        ..AccessibleText::default()
    });
    [
        button_at(rect, None),
        button_at(unit_rect(), Some(rect)),
        labelled,
    ]
    .map(|node| AccessibilityChange::Set(Box::new(node)))
}

fn drawings_with_rect(rect: Rect) -> Result<[SceneElement; 3], UnbalancedRestore> {
    Ok([
        leaf_drawing(DrawCommand::Fill {
            shape: rect.into(),
            brush: Color::WHITE.into(),
        })?,
        leaf_drawing(DrawCommand::Clip {
            rect,
            corners: Corners::<Dp>::default().into(),
        })?,
        group_with(SlotChange::Clip(Some(Slot::Value(RoundedRect::new(
            rect,
            Corners::default(),
        ))))),
    ])
}

#[test]
fn an_accessible_node_whose_rects_are_not_finite_fails_to_decode_and_to_encode()
-> Result<(), TestError> {
    for number in NOT_FINITE {
        let numbers = [number, 0.0, 1.0, 1.0];
        let placed = nodes_with_rect(rect_of(PLACEHOLDER_RECT));
        for (placed, outside) in placed.iter().zip(nodes_with_rect(rect_of(numbers))) {
            let stream = with_placeholder_rect_replaced(&accessibility_frames(placed)?, numbers);
            assert_eq!(guest_failure(&stream)?, Some(refused(not_finite(number))));
            assert!(matches!(
                accessibility_change_written(outside)?,
                Err(FrameWriteError::Encode(_))
            ));
        }
    }
    Ok(())
}

#[test]
fn an_accessible_node_whose_rects_have_a_negative_size_or_a_far_edge_past_the_largest_number_fails_to_decode_and_to_encode()
-> Result<(), TestError> {
    for placed in nodes_with_rect(rect_of(PLACEHOLDER_RECT)) {
        assert_eq!(guest_failure(&accessibility_frames(&placed)?)?, None);
    }
    for numbers in MALFORMED_RECTS {
        let placed = nodes_with_rect(rect_of(PLACEHOLDER_RECT));
        for (placed, malformed) in placed.iter().zip(nodes_with_rect(rect_of(numbers))) {
            let stream = with_placeholder_rect_replaced(&accessibility_frames(placed)?, numbers);
            assert_fails_to_decode(guest_failure(&stream)?.as_ref(), &format!("{numbers:?}"));
            assert!(
                matches!(
                    accessibility_change_written(malformed)?,
                    Err(FrameWriteError::Encode(_))
                ),
                "{numbers:?} encodes"
            );
        }
    }
    Ok(())
}

#[test]
fn a_drawn_rect_that_is_not_finite_fails_to_decode_and_to_encode() -> Result<(), TestError> {
    for number in NOT_FINITE {
        let numbers = [0.0, number, 1.0, 1.0];
        let placed = drawings_with_rect(rect_of(PLACEHOLDER_RECT))?;
        for (placed, outside) in placed.iter().zip(drawings_with_rect(rect_of(numbers))?) {
            let stream = with_placeholder_rect_replaced(&scene_frames(placed)?, numbers);
            assert_eq!(scene_failure(&stream)?, Some(refused(not_finite(number))));
            assert!(matches!(
                scene_element_written(outside)?,
                Err(FrameWriteError::Encode(_))
            ));
        }
    }
    Ok(())
}

#[test]
fn a_drawn_rect_with_a_negative_size_or_a_far_edge_past_the_largest_number_fails_to_decode_and_to_encode()
-> Result<(), TestError> {
    for placed in drawings_with_rect(rect_of(PLACEHOLDER_RECT))? {
        assert_eq!(scene_failure(&scene_frames(&placed)?)?, None);
    }
    for numbers in MALFORMED_RECTS {
        let placed = drawings_with_rect(rect_of(PLACEHOLDER_RECT))?;
        for (placed, malformed) in placed.iter().zip(drawings_with_rect(rect_of(numbers))?) {
            let stream = with_placeholder_rect_replaced(&scene_frames(placed)?, numbers);
            assert_fails_to_decode(scene_failure(&stream)?.as_ref(), &format!("{numbers:?}"));
            assert!(
                matches!(
                    scene_element_written(malformed)?,
                    Err(FrameWriteError::Encode(_))
                ),
                "{numbers:?} encodes"
            );
        }
    }
    Ok(())
}

#[test]
fn a_scene_change_with_a_number_that_is_not_finite_fails_to_decode_and_to_encode()
-> Result<(), TestError> {
    for number in NOT_FINITE {
        let shifted = Affine {
            translation: point(number, 0.0),
            ..Affine::IDENTITY
        };
        let elements = [
            group_with(SlotChange::Opacity(Slot::Value(number))),
            group_with(SlotChange::Transform(Slot::Value(Affine {
                xx: number,
                ..Affine::IDENTITY
            }))),
            group_with(SlotChange::Transform(Slot::Value(shifted))),
            leaf_drawing(DrawCommand::Transform(shifted))?,
        ];
        for element in elements {
            assert_eq!(
                scene_element_failure(&element)?,
                Some(refused(not_finite(number)))
            );
            assert_eq!(scene_element_refusal(element)?, Some(not_finite(number)));
        }
    }
    Ok(())
}

#[test]
fn a_clip_with_infinite_corner_radii_draws_a_pill_while_a_radius_that_is_not_a_number_or_negative_fails()
-> Result<(), TestError> {
    let pill = group_with(SlotChange::Clip(Some(Slot::Value(rounded(Corners::all(
        Dp::INFINITY,
    ))))));
    let agreed = agree_in_memory()?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    let mut flow = ListFlow::scene();
    flow.pull(1);
    flow.replace(scene_head(), [pill.clone()].into_iter())?;
    flow.write_to(&mut writer)?;
    drop(writer);
    let received = receive_guest_reads(&mut MessageReader::<_, GuestToHost>::new(
        FrameReader::new(stream.as_slice()),
        agreed,
    ));
    assert_eq!(received.failure, None);
    assert_eq!(
        received.items.get(1),
        Some(&ReceivedGuestRead::Scene(ReceivedList::Element(encode(
            &pill
        ))))
    );
    for radius in [f64::NAN, -1.0, f64::NEG_INFINITY] {
        let clip = group_with(SlotChange::Clip(Some(Slot::Value(rounded(Corners::all(
            Dp::new(radius),
        ))))));
        let refusal = WireRefusal::NumberOutside {
            number: RefusedNumber(radius),
            domain: NumberDomain::CornerRadius,
        };
        assert_eq!(scene_element_failure(&clip)?, Some(refused(refusal)));
        assert_eq!(scene_element_refusal(clip)?, Some(refusal));
    }
    Ok(())
}

#[test]
fn a_surface_request_without_pixels_fails_to_decode() -> Result<(), TestError> {
    for size in [
        PixelSize::new(0, 0),
        PixelSize::new(0, 64),
        PixelSize::new(64, 0),
    ] {
        let stream = head(&(
            MESSAGE,
            REQUEST_PICTURE_SURFACE,
            PictureId(7),
            size,
            PREMULTIPLIED_SRGB_RGBA8,
        ))?;
        assert_fails_to_decode(guest_failure(&stream)?.as_ref(), &format!("{size:?}"));
    }
    let drawable = head(&(
        MESSAGE,
        REQUEST_PICTURE_SURFACE,
        PictureId(7),
        PixelSize::new(1, 1),
        PREMULTIPLIED_SRGB_RGBA8,
    ))?;
    assert_eq!(guest_failure(&drawable)?, None);
    Ok(())
}
