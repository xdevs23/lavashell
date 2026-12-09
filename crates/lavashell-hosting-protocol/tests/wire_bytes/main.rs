// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod frame_timing;
mod surfaces;

use lavashell_core::accessibility::{
    AccessibilityAction, AccessibleNode, AccessibleState, ActionKinds, ActionRequest, LiveRegion,
    Relations, Role,
};
use lavashell_core::geometry::{
    FinitePoint, Insets, NonNegativeInsets, NonNegativeSize, Point, Rect, Size,
};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::keyboard::Key;
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{ContrastPreference, MotionPreference, TextScaling};
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::tree::{Change, Content, Node, Packet, SceneNodeId, Slot, SlotChange};
use lavashell_core::ui::NodeId;
use lavashell_core::units::{Density, Dp, NumberError};
use lavashell_core::view::{Cursor, InputAnswer, InputEvent};
use lavashell_core::window::ResizeEdge;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityControl, AccessibilityHead, AccessibilityRevision,
    AgreedVersion, BaseNotFinished, FocusRequest, FormatListedTwice, ForwardedInput, FrameReader,
    FrameWriteError, FrameWriter, GuestHello, GuestList, GuestMessage, GuestToHost, GuestViewport,
    HandshakeError, HelloReader, HostFacts, HostMessage, HostToGuest, InputSequence, InputVerdict,
    ListFlow, ListLengthOutsideBounds, ListPull, MessageWriteError, MessageWriter, NonZeroDuration,
    SceneElement, SceneHead, SceneRevision, SurfaceId, SurfacePlacement, TextInput, UpdateBase,
};
use lavashell_test_frame_streams::{MessagePart, agree_in_memory, write_stream};
use std::iter;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    Formats(#[from] FormatListedTwice),
    #[error(transparent)]
    ListLength(#[from] ListLengthOutsideBounds),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error(transparent)]
    Encoding(#[from] postcard::Error),
    #[error(transparent)]
    SceneBase(#[from] BaseNotFinished<SceneRevision>),
    #[error(transparent)]
    AccessibilityBase(#[from] BaseNotFinished<AccessibilityRevision>),
    #[error(transparent)]
    Packet(#[from] UnbalancedRestore),
    #[error("a duration of zero has no non-zero form")]
    ZeroDuration,
}

const HEAD: u8 = 0;
const ELEMENT: u8 = 1;
const END: u8 = 2;

fn frame(header: &[u8], payload: &[u8]) -> Vec<u8> {
    [header, payload].concat()
}

fn non_zero(number: u32) -> NonZeroU32 {
    NonZeroU32::MIN.saturating_add(number - 1)
}

fn guest_bytes(agreed: AgreedVersion, message: GuestMessage) -> Result<Vec<u8>, MessageWriteError> {
    let mut stream = Vec::new();
    MessageWriter::<_, GuestToHost>::new(FrameWriter::new(&mut stream), agreed)
        .write_message(message)?;
    Ok(stream)
}

fn host_bytes(agreed: AgreedVersion, message: &HostMessage) -> Result<Vec<u8>, MessageWriteError> {
    let mut stream = Vec::new();
    MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut stream), agreed)
        .write_message(message)?;
    Ok(stream)
}

fn numbers(numbers: &[f64]) -> Vec<u8> {
    numbers.iter().copied().flat_map(f64::to_le_bytes).collect()
}

fn payload(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn sixty_hertz() -> Result<NonZeroDuration, TestError> {
    NonZeroDuration::new(Duration::from_nanos(16_666_667)).ok_or(TestError::ZeroDuration)
}

const SIXTY_HERTZ_BYTES: [u8; 5] = [0, 0xab, 0xa0, 0xf9, 0x07];

fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect::new(Dp::new(x), Dp::new(y), Dp::new(width), Dp::new(height))
}

#[test]
fn the_hellos_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let mut hello = Vec::new();
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut hello))?;
    assert_eq!(hello, [HEAD, 1, 1]);
    let mut accepted = Vec::new();
    let agreed = HelloReader::new(FrameReader::new(hello.as_slice()))
        .read_guest_hello()?
        .answer(&mut FrameWriter::new(&mut accepted))?;
    assert_eq!(accepted, [HEAD, 1, 0]);
    assert_eq!(agreed.version(), GuestHello::CURRENT.version());
    let newer = write_stream(&[MessagePart::Head(2_u32)])?;
    let mut refused = Vec::new();
    let refusal = HelloReader::new(FrameReader::new(newer.as_slice()))
        .read_guest_hello()?
        .answer(&mut FrameWriter::new(&mut refused));
    assert!(matches!(refusal, Err(HandshakeError::Unsupported(_))));
    assert_eq!(refused, [HEAD, 3, 1, 1, 1]);
    Ok(())
}

#[test]
fn guest_state_and_input_messages_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let verdict = |sequence, outcome| {
        GuestMessage::InputVerdict(InputVerdict {
            sequence: InputSequence(sequence),
            outcome,
        })
    };
    let preferred = NonNegativeSize::try_new(Size::new(Dp::new(2.0), Dp::new(0.5)))?;
    let preferred_bytes: Vec<u8> = [0, 10]
        .into_iter()
        .chain(2.0_f64.to_le_bytes())
        .chain(0.5_f64.to_le_bytes())
        .collect();
    let cases = [
        (
            verdict(300, InputAnswer::Handled),
            5,
            vec![0, 6, 0xac, 0x02, 0],
        ),
        (verdict(1, InputAnswer::Unhandled), 4, vec![0, 6, 1, 1]),
        (GuestMessage::DestroySurface(SurfaceId(7)), 3, vec![0, 5, 7]),
        (GuestMessage::Cursor(Cursor::Text), 3, vec![0, 7, 2]),
        (
            GuestMessage::Cursor(Cursor::Resize(ResizeEdge::BottomLeft)),
            4,
            vec![0, 7, 3, 5],
        ),
        (GuestMessage::TextSession(None), 3, vec![0, 8, 0]),
        (GuestMessage::Focus(FocusRequest::Take), 3, vec![0, 9, 0]),
        (GuestMessage::Focus(FocusRequest::Release), 3, vec![0, 9, 1]),
        (GuestMessage::PreferredSize(preferred), 18, preferred_bytes),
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
fn guest_list_batches_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let mut stream = Vec::new();
    let mut scene = ListFlow::scene();
    scene.pull(1);
    scene.replace(
        SceneHead {
            revision: SceneRevision(3),
            base: UpdateBase::Empty,
        },
        (5..7).map(|id| {
            SceneElement::Change(Change::Remove {
                id: SceneNodeId(id),
            })
        }),
    )?;
    let mut accessibility = ListFlow::accessibility();
    accessibility.pull(1);
    accessibility.replace(
        AccessibilityHead {
            revision: AccessibilityRevision(9),
            base: UpdateBase::Empty,
            root: NodeId::ROOT,
            focus: Some(NodeId(12)),
        },
        [AccessibilityChange::Remove(NodeId(13))].into_iter(),
    )?;
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    scene.write_to(&mut writer)?;
    accessibility.write_to(&mut writer)?;
    scene.pull(2);
    scene.write_to(&mut writer)?;
    drop(writer);
    let expected = [
        frame(&[HEAD, 4], &[1, 0, 3, 0]),
        frame(&[ELEMENT, 3], &[0, 1, 5]),
        vec![END],
        frame(&[HEAD, 7], &[2, 0, 9, 0, 1, 1, 12]),
        frame(&[ELEMENT, 2], &[1, 13]),
        vec![END],
        frame(&[HEAD, 3], &[2, 2, 9]),
        frame(&[HEAD, 3], &[1, 1, 3]),
        frame(&[ELEMENT, 3], &[0, 1, 6]),
        vec![END],
        frame(&[HEAD, 3], &[1, 2, 3]),
    ]
    .concat();
    assert_eq!(stream, expected);
    Ok(())
}

#[test]
fn updates_of_the_first_version_keep_the_bytes_of_their_base() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let mut scene = ListFlow::scene();
    scene.pull(1);
    let mut accessibility = ListFlow::accessibility();
    accessibility.pull(1);
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    for (revision, base) in [
        (3, UpdateBase::Empty),
        (4, UpdateBase::Previous(SceneRevision(3))),
    ] {
        let head = SceneHead {
            revision: SceneRevision(revision),
            base,
        };
        scene.replace(head, iter::empty())?;
        scene.write_to(&mut writer)?;
    }
    let accessibility_bases = [
        (9, UpdateBase::Empty),
        (300, UpdateBase::Previous(AccessibilityRevision(9))),
    ];
    for (revision, base) in accessibility_bases {
        let head = AccessibilityHead {
            revision: AccessibilityRevision(revision),
            base,
            root: NodeId::ROOT,
            focus: None,
        };
        accessibility.replace(head, iter::empty())?;
        accessibility.write_to(&mut writer)?;
    }
    drop(writer);
    let expected = [
        frame(&[HEAD, 4], &[1, 0, 3, 0]),
        vec![END],
        frame(&[HEAD, 3], &[1, 2, 3]),
        frame(&[HEAD, 5], &[1, 0, 4, 1, 3]),
        vec![END],
        frame(&[HEAD, 3], &[1, 2, 4]),
        frame(&[HEAD, 6], &[2, 0, 9, 0, 1, 0]),
        vec![END],
        frame(&[HEAD, 3], &[2, 2, 9]),
        frame(&[HEAD, 8], &[2, 0, 0xac, 0x02, 1, 9, 1, 0]),
        vec![END],
        frame(&[HEAD, 4], &[2, 2, 0xac, 0x02]),
    ]
    .concat();
    assert_eq!(stream, expected);
    Ok(())
}

#[test]
fn host_state_messages_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let viewport = HostMessage::Viewport(GuestViewport {
        size: NonNegativeSize::try_new(Size::new(Dp::new(360.0), Dp::new(240.0)))?,
        density: Density::ONE,
        insets: NonNegativeInsets::try_new(Insets {
            top: Dp::new(24.0),
            ..Insets::default()
        })?,
    });
    let viewport_bytes: Vec<u8> = [0]
        .into_iter()
        .chain(
            [360.0_f64, 240.0, 1.0, 24.0, 0.0, 0.0, 0.0]
                .into_iter()
                .flat_map(f64::to_le_bytes),
        )
        .collect();
    let facts = HostMessage::Facts(HostFacts {
        color_scheme: ColorScheme::Dark,
        motion: MotionPreference::Reduced,
        text_scaling: TextScaling::default(),
        layout_direction: LayoutDirection::RightToLeft,
        scroll_physics: ScrollPhysics::AOSP_DEFAULT,
        contrast: ContrastPreference::More,
        reduced_transparency: true,
    });
    let facts_bytes = payload(&[
        &[1, 1, 1, 0],
        &numbers(&[1.0]),
        &[1],
        &numbers(&[50.0, 8000.0, 0.015]),
        &[1, 1],
    ]);
    let pull = HostMessage::Pull(ListPull {
        list: GuestList::Accessibility,
        count: 300,
    });
    let cases = [
        (viewport, 57, viewport_bytes),
        (facts, 39, facts_bytes),
        (pull, 4, vec![8, 1, 0xac, 0x02]),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            host_bytes(agreed, &message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}

#[test]
fn input_and_text_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let pointer = |event| {
        HostMessage::Input(ForwardedInput {
            sequence: InputSequence(9),
            event,
        })
    };
    let point = |x, y| Point::new(Dp::new(x), Dp::new(y));
    let typed = |command| {
        HostMessage::Text(TextInput {
            session: SessionId(4),
            command,
        })
    };
    let cases = [
        (pointer(InputEvent::Leave), 3, vec![2, 9, 0]),
        (pointer(InputEvent::WindowFocus(true)), 4, vec![2, 9, 2, 1]),
        (
            pointer(InputEvent::Move(point(1.5, -2.0))),
            19,
            payload(&[&[2, 9, 6], &numbers(&[1.5, -2.0])]),
        ),
        (
            pointer(InputEvent::Scroll {
                at: point(0.0, 4.0),
                delta: point(0.0, -3.0),
            }),
            35,
            payload(&[&[2, 9, 13], &numbers(&[0.0, 4.0, 0.0, -3.0])]),
        ),
        (
            pointer(InputEvent::Key {
                key: Key::Character('é'),
                shift: true,
            }),
            8,
            vec![2, 9, 15, 28, 2, 0xc3, 0xa9, 1],
        ),
        (
            pointer(InputEvent::KeyRelease(Key::Enter)),
            4,
            vec![2, 9, 3, 1],
        ),
        (
            typed(TextCommand::Commit("ok".to_owned())),
            6,
            vec![3, 4, 0, 2, b'o', b'k'],
        ),
        (
            typed(TextCommand::DeleteSurrounding {
                before: 2,
                after: 1,
            }),
            5,
            vec![3, 4, 2, 2, 1],
        ),
        (typed(TextCommand::Key(Key::Tab)), 4, vec![3, 4, 4, 0]),
        (
            typed(TextCommand::SetSelection {
                cursor: 5,
                anchor: 1,
            }),
            5,
            vec![3, 4, 6, 5, 1],
        ),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            host_bytes(agreed, &message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}

#[test]
fn scene_elements_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let empty_leaf = Node::Leaf(Content::Packet(Packet::new(Arc::from([]))?));
    let elements = [
        (
            SceneElement::Change(Change::Insert {
                id: SceneNodeId(2),
                parent: None,
                index: 0,
                node: empty_leaf,
            }),
            8,
            vec![0, 0, 2, 0, 0, 1, 0, 0],
        ),
        (
            SceneElement::Change(Change::Remove { id: SceneNodeId(5) }),
            3,
            vec![0, 1, 5],
        ),
        (
            SceneElement::Change(Change::Move {
                id: SceneNodeId(6),
                parent: Some(SceneNodeId(1)),
                index: 300,
            }),
            7,
            vec![0, 2, 6, 1, 1, 0xac, 0x02],
        ),
        (
            SceneElement::Change(Change::SetSlot {
                id: SceneNodeId(1),
                slot: SlotChange::Opacity(Slot::Value(0.5)),
            }),
            13,
            payload(&[&[0, 4, 1, 1, 0], &numbers(&[0.5])]),
        ),
        (
            SceneElement::ShowSurface(SurfacePlacement {
                leaf: SceneNodeId(3),
                surface: SurfaceId(7),
                origin: FinitePoint::try_new(Point::new(Dp::new(-4.0), Dp::new(8.5)))?,
            }),
            19,
            payload(&[&[1, 3, 7], &numbers(&[-4.0, 8.5])]),
        ),
    ];
    let mut flow = ListFlow::scene();
    flow.pull(u32::MAX);
    flow.replace(
        SceneHead {
            revision: SceneRevision(1),
            base: UpdateBase::Empty,
        },
        elements.iter().map(|(element, _, _)| element.clone()),
    )?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    flow.write_to(&mut writer)?;
    drop(writer);
    let mut expected = frame(&[HEAD, 4], &[1, 0, 1, 0]);
    for (_, length, bytes) in &elements {
        expected.extend(frame(&[ELEMENT, *length], bytes));
    }
    expected.push(END);
    expected.extend(frame(&[HEAD, 3], &[1, 2, 1]));
    assert_eq!(stream, expected);
    Ok(())
}

#[test]
fn a_set_accessible_node_of_the_first_version_keeps_its_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let button = AccessibleNode {
        id: NodeId(12),
        role: Role::Button,
        heading_level: None,
        name: Some("Play".to_owned()),
        description: None,
        value: None,
        bounds: rect(4.0, 8.0, 120.0, 90.0),
        visible_bounds: None,
        children: vec![NodeId(13)],
        state: AccessibleState::default(),
        actions: ActionKinds::default(),
        relations: Relations::default(),
        live: LiveRegion::Polite,
        range: None,
        collection: None,
        item: None,
        text: None,
    };
    let mut flow = ListFlow::accessibility();
    flow.pull(1);
    flow.replace(
        AccessibilityHead {
            revision: AccessibilityRevision(2),
            base: UpdateBase::Empty,
            root: NodeId(12),
            focus: None,
        },
        [AccessibilityChange::Set(Box::new(button))].into_iter(),
    )?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    flow.write_to(&mut writer)?;
    drop(writer);
    let set_button = payload(&[
        &[0, 12, 3, 0, 1, 4, b'P', b'l', b'a', b'y', 0, 0],
        &numbers(&[4.0, 8.0, 120.0, 90.0]),
        &[0, 1, 13],
        &[0; 10],
        &[0],
        &[0, 0, 0, 0, 0],
        &[1, 0, 0, 0, 0],
    ]);
    let expected = [
        frame(&[HEAD, 6], &[2, 0, 2, 0, 12, 0]),
        frame(&[ELEMENT, 68], &set_button),
        vec![END],
        frame(&[HEAD, 3], &[2, 2, 2]),
    ]
    .concat();
    assert_eq!(stream, expected);
    Ok(())
}

#[test]
fn host_accessibility_control_messages_of_the_first_version_keep_their_bytes()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    assert_eq!(
        host_bytes(
            agreed,
            &HostMessage::Accessibility(AccessibilityControl::Activate)
        )?,
        frame(&[HEAD, 2], &[9, 0])
    );
    assert_eq!(
        host_bytes(
            agreed,
            &HostMessage::Accessibility(AccessibilityControl::Deactivate)
        )?,
        frame(&[HEAD, 2], &[9, 1])
    );
    assert_eq!(
        host_bytes(
            agreed,
            &HostMessage::Accessibility(AccessibilityControl::Action(ActionRequest {
                target: NodeId(7),
                action: AccessibilityAction::Activate,
            }))
        )?,
        frame(&[HEAD, 4], &[9, 2, 7, 1])
    );
    Ok(())
}
