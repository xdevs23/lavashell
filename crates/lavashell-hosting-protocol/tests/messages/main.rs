// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

#[path = "../attached_messages/mod.rs"]
mod attached_messages;
mod attachment_order;
#[path = "../fixtures/mod.rs"]
mod fixtures;

use attached_messages::{handed_buffers, released};
use fixtures::{facts_in, pointer_move, present_now, pull, request_surface, viewport_of_width};
use lavashell_core::accessibility::{
    AccessibilityAction, AccessibleNode, AccessibleState, AccessibleValue, ActionKinds,
    ActionRequest, LiveRegion, Relations, Role,
};
use lavashell_core::geometry::{Color, FinitePoint, PixelSize, Point, Rect};
use lavashell_core::image::{Image, ImageFit, PixelFormat, PixelImageError};
use lavashell_core::input_method::{SessionId, TextCommand};
use lavashell_core::platform::ColorScheme;
use lavashell_core::retained::UnbalancedRestore;
use lavashell_core::scene::DrawCommand;
use lavashell_core::scene::tree::{
    Change, Content, Group, ImageLeaf, Node, Packet, SceneNodeId, SceneTree, Slot, SlotChange,
};
use lavashell_core::ui::NodeId;
use lavashell_core::units::{Dp, NumberError};
use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityControl, AccessibilityHead, AccessibilityRevision,
    AgreedVersion, BaseNotFinished, FrameReader, FrameWriteError, FrameWriter, GuestList,
    GuestMessage, GuestRead, GuestToHost, HandshakeError, HostMessage, HostToGuest, ListFlow,
    ListLengthOutsideBounds, ListRead, ListRevision, MessageReadError, MessageReader,
    MessageWriteError, MessageWriter, SceneElement, SceneHead, SceneRevision, SurfaceAnswer,
    SurfaceId, SurfaceOutcome, SurfacePlacement, SurfaceRefusal, TextInput, UpdateBase,
};
use lavashell_test_frame_streams::{
    GuestSend, GuestStreamError, Interruption, MessagePart, PausingStream, Piece,
    ReceivedGuestRead, ReceivedList, agree_in_memory, encode, receive_guest_reads,
    receive_host_messages, whole_list, write_guest_stream, write_stream,
};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    ListLength(#[from] ListLengthOutsideBounds),
    #[error(transparent)]
    Encode(#[from] postcard::Error),
    #[error(transparent)]
    GuestStream(#[from] GuestStreamError),
    #[error(transparent)]
    SceneBase(#[from] BaseNotFinished<SceneRevision>),
    #[error(transparent)]
    Read(#[from] MessageReadError),
    #[error(transparent)]
    Packet(#[from] UnbalancedRestore),
    #[error(transparent)]
    Length(#[from] std::num::TryFromIntError),
    #[error(transparent)]
    Pixels(#[from] PixelImageError),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error("the reader returned {0}")]
    Unexpected(&'static str),
}

const SCENE_LIST: u8 = 1;
const ACCESSIBILITY_LIST: u8 = 2;
const OPENS: u8 = 0;
const CONTINUES: u8 = 1;
const FINISHED: u8 = 2;

fn length_of_end_and_finished(list: u8, revision: u64) -> Result<usize, TestError> {
    let tail = write_stream(&[
        MessagePart::End,
        MessagePart::Head((list, FINISHED, revision)),
    ])?;
    Ok(tail.len())
}

fn guest_reader(stream: &[u8], agreed: AgreedVersion) -> MessageReader<&[u8], GuestToHost> {
    MessageReader::new(FrameReader::new(stream), agreed)
}

fn rect() -> Rect {
    Rect::new(Dp::new(4.0), Dp::new(8.0), Dp::new(120.0), Dp::new(90.0))
}

fn scene_head() -> SceneHead {
    SceneHead {
        revision: SceneRevision(3),
        base: UpdateBase::Empty,
    }
}

fn leaf(commands: impl Into<Arc<[DrawCommand]>>) -> Result<Node, UnbalancedRestore> {
    Ok(Node::Leaf(Content::Packet(Packet::new(commands.into())?)))
}

fn scene_of_a_card_with_a_surface() -> Result<Vec<SceneElement>, TestError> {
    let fill = DrawCommand::Fill {
        shape: rect().into(),
        brush: Color::WHITE.into(),
    };
    Ok(vec![
        SceneElement::Change(Change::Insert {
            id: SceneNodeId(1),
            parent: None,
            index: 0,
            node: Node::Group(Group::default()),
        }),
        SceneElement::Change(Change::Insert {
            id: SceneNodeId(2),
            parent: Some(SceneNodeId(1)),
            index: 0,
            node: leaf([fill])?,
        }),
        SceneElement::Change(Change::Insert {
            id: SceneNodeId(3),
            parent: Some(SceneNodeId(1)),
            index: 1,
            node: leaf([])?,
        }),
        SceneElement::ShowSurface(SurfacePlacement {
            leaf: SceneNodeId(3),
            surface: SurfaceId(7),
            origin: FinitePoint::try_new(Point::new(Dp::new(-4.0), Dp::new(8.0)))?,
        }),
        SceneElement::Change(Change::SetSlot {
            id: SceneNodeId(1),
            slot: SlotChange::Opacity(Slot::Value(0.5)),
        }),
    ])
}

fn accessibility_head() -> AccessibilityHead {
    AccessibilityHead {
        revision: AccessibilityRevision(9),
        base: UpdateBase::Empty,
        root: NodeId::ROOT,
        focus: Some(NodeId(12)),
    }
}

fn accessibility_changes() -> Vec<AccessibilityChange> {
    let button = AccessibleNode {
        id: NodeId(12),
        role: Role::Button,
        heading_level: None,
        name: Some("Play".to_owned()),
        description: None,
        value: None,
        bounds: rect(),
        visible_bounds: None,
        children: Vec::new(),
        state: AccessibleState::default(),
        actions: ActionKinds::default(),
        relations: Relations::default(),
        live: LiveRegion::default(),
        range: None,
        collection: None,
        item: None,
        text: None,
    };
    vec![
        AccessibilityChange::Set(Box::new(button)),
        AccessibilityChange::Remove(NodeId(13)),
    ]
}

fn guest_sends() -> Result<Vec<GuestSend>, TestError> {
    Ok(vec![
        GuestSend::Message(GuestMessage::Cursor(Cursor::Pointer)),
        GuestSend::Scene(scene_head(), scene_of_a_card_with_a_surface()?),
        GuestSend::Message(request_surface(7)),
        GuestSend::Accessibility(accessibility_head(), accessibility_changes()),
        GuestSend::Message(present_now(7, Some(0))),
    ])
}

fn expected_guest_reads() -> Result<Vec<ReceivedGuestRead>, TestError> {
    let scene = whole_list(scene_head(), &scene_of_a_card_with_a_surface()?);
    let accessibility = whole_list(accessibility_head(), &accessibility_changes());
    Ok([ReceivedGuestRead::Message(encode(&GuestMessage::Cursor(
        Cursor::Pointer,
    )))]
    .into_iter()
    .chain(scene.into_iter().map(ReceivedGuestRead::Scene))
    .chain([ReceivedGuestRead::Message(encode(&request_surface(7)))])
    .chain(
        accessibility
            .into_iter()
            .map(ReceivedGuestRead::Accessibility),
    )
    .chain([ReceivedGuestRead::Message(encode(&present_now(7, Some(0))))])
    .collect())
}

fn one_byte_after_each_pause(sent: &[u8]) -> Vec<Piece> {
    vec![
        Piece {
            arrives_after: Interruption::Pause,
            length: 1
        };
        sent.len()
    ]
}

fn host_messages() -> Result<Vec<HostMessage>, TestError> {
    Ok(vec![
        viewport_of_width(360.0)?,
        facts_in(ColorScheme::Dark),
        pointer_move(1, 20.0),
        HostMessage::Text(TextInput {
            session: SessionId(4),
            command: TextCommand::Commit("ok".to_owned()),
        }),
        handed_buffers(7, [0, 1])?,
        HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(8),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::UnsupportedFormat),
        }),
        HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(9),
            outcome: SurfaceOutcome::Refused(SurfaceRefusal::Unavailable),
        }),
        HostMessage::SurfaceLost(SurfaceId(7)),
        released(7, Some(2)),
        released(7, None),
        pull(GuestList::Scene, 12),
    ])
}

#[test]
fn guest_messages_and_their_lists_read_back_whole_and_one_byte_after_each_pause()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sent = write_guest_stream(agreed, guest_sends()?)?;
    let whole = receive_guest_reads(&mut guest_reader(&sent, agreed));
    assert_eq!(whole.items, expected_guest_reads()?);
    assert_eq!(whole.failure, None);
    let pieces = one_byte_after_each_pause(&sent);
    let paused = receive_guest_reads(&mut MessageReader::new(
        FrameReader::new(PausingStream::new(&sent, &pieces)),
        agreed,
    ));
    assert_eq!(paused, whole);
    Ok(())
}

#[test]
fn host_messages_read_back_whole_and_one_byte_after_each_pause() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let mut sent = Vec::new();
    let mut writer = MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut sent), agreed);
    for message in host_messages()? {
        writer.write_message(&message)?;
    }
    drop(writer);
    let pieces = one_byte_after_each_pause(&sent);
    let paused = receive_host_messages(&mut MessageReader::new(
        FrameReader::new(PausingStream::new(&sent, &pieces)),
        agreed,
    ));
    assert_eq!(paused.items, host_messages()?);
    assert_eq!(paused.failure, None);
    Ok(())
}

#[test]
fn a_pause_inside_a_list_keeps_the_position_and_the_next_read_hands_out_the_next_element()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let scene = scene_of_a_card_with_a_surface()?;
    let sent = write_guest_stream(agreed, vec![GuestSend::Scene(scene_head(), scene.clone())])?;
    let head_and_first = write_guest_stream(
        agreed,
        vec![GuestSend::Scene(scene_head(), scene[..1].to_vec())],
    )?;
    let arrived = head_and_first.len() - length_of_end_and_finished(SCENE_LIST, 3)?;
    let pieces = [
        Piece {
            arrives_after: Interruption::Pause,
            length: u16::try_from(arrived)?,
        },
        Piece {
            arrives_after: Interruption::Pause,
            length: 1,
        },
        Piece {
            arrives_after: Interruption::Pause,
            length: u16::MAX,
        },
    ];
    let mut reader = MessageReader::<_, GuestToHost>::new(
        FrameReader::new(PausingStream::new(&sent, &pieces)),
        agreed,
    );
    assert!(matches!(reader.read(), Err(error) if error.waits_for_input()));
    assert!(matches!(
        reader.read()?,
        Some(GuestRead::Scene(ListRead::Opened(head))) if head == scene_head()
    ));
    let Some(GuestRead::Scene(ListRead::Element(first))) = reader.read()? else {
        return Err(TestError::Unexpected("no first element"));
    };
    assert_eq!(encode(&first), encode(&scene[0]));
    for pause in [
        "before a byte of the second element",
        "inside the second element",
    ] {
        assert!(
            matches!(reader.read(), Err(error) if error.waits_for_input()),
            "no pause {pause}"
        );
    }
    let rest = receive_guest_reads(&mut reader);
    let mut expected: Vec<_> = (scene[1..].iter())
        .map(|element| ReceivedGuestRead::Scene(ReceivedList::Element(encode(element))))
        .collect();
    expected.extend([
        ReceivedGuestRead::Scene(ReceivedList::BatchEnded),
        ReceivedGuestRead::Scene(ReceivedList::Finished(scene_head().revision)),
    ]);
    assert_eq!(rest.items, expected);
    assert_eq!(rest.failure, None);
    Ok(())
}

#[test]
fn a_list_of_no_elements_reads_back_as_an_opened_and_finished_revision() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sent = write_guest_stream(
        agreed,
        vec![GuestSend::Accessibility(accessibility_head(), Vec::new())],
    )?;
    let expected: Vec<_> = whole_list(accessibility_head(), &[])
        .into_iter()
        .map(ReceivedGuestRead::Accessibility)
        .collect();
    assert_eq!(
        receive_guest_reads(&mut guest_reader(&sent, agreed)).items,
        expected
    );
    Ok(())
}

#[test]
fn a_stream_that_ends_inside_a_list_fails_after_the_elements_that_arrived() -> Result<(), TestError>
{
    let agreed = agree_in_memory()?;
    let sent = write_guest_stream(
        agreed,
        vec![GuestSend::Accessibility(
            accessibility_head(),
            accessibility_changes(),
        )],
    )?;
    let without_ends = &sent[..sent.len() - length_of_end_and_finished(ACCESSIBILITY_LIST, 9)?];
    let received = receive_guest_reads(&mut guest_reader(without_ends, agreed));
    let mut expected = whole_list(accessibility_head(), &accessibility_changes());
    expected.truncate(expected.len() - 2);
    assert_eq!(
        received.items,
        expected
            .into_iter()
            .map(ReceivedGuestRead::Accessibility)
            .collect::<Vec<_>>()
    );
    assert_eq!(received.failure, Some(MessageReadError::EndedInsideList));
    Ok(())
}

fn unfinished_accessibility_then_message(agreed: AgreedVersion) -> Result<Vec<u8>, TestError> {
    let list = write_guest_stream(
        agreed,
        vec![GuestSend::Accessibility(
            accessibility_head(),
            accessibility_changes(),
        )],
    )?;
    let message = write_guest_stream(
        agreed,
        vec![GuestSend::Message(GuestMessage::DestroySurface(SurfaceId(
            1,
        )))],
    )?;
    let without_ends = list.len() - length_of_end_and_finished(ACCESSIBILITY_LIST, 9)?;
    Ok([
        &list[..without_ends],
        message.as_slice(),
        message.as_slice(),
    ]
    .concat())
}

#[test]
fn a_head_inside_a_list_fails_and_every_later_read_fails_without_reading_the_stream()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sent = unfinished_accessibility_then_message(agreed)?;
    let mut reader = guest_reader(&sent, agreed);
    let received = receive_guest_reads(&mut reader);
    assert_eq!(received.failure, Some(MessageReadError::HeadInsideList));
    for later in 1..=3 {
        assert!(
            matches!(reader.read(), Err(MessageReadError::AfterFailure)),
            "read {later} after the failure"
        );
    }
    Ok(())
}

#[test]
fn a_malformed_head_fails_and_the_valid_messages_behind_it_are_never_read() -> Result<(), TestError>
{
    let agreed = agree_in_memory()?;
    let mut sent = write_stream(&[MessagePart::Head(u32::MAX)])?;
    sent.extend(write_guest_stream(
        agreed,
        vec![GuestSend::Message(GuestMessage::Cursor(Cursor::Text))],
    )?);
    let mut host = MessageReader::<_, GuestToHost>::new(FrameReader::new(sent.as_slice()), agreed);
    assert!(matches!(host.read(), Err(MessageReadError::Fields(_))));
    assert!(matches!(host.read(), Err(MessageReadError::AfterFailure)));
    let mut guest = MessageReader::<_, HostToGuest>::new(FrameReader::new(sent.as_slice()), agreed);
    assert!(matches!(guest.read(), Err(MessageReadError::Fields(_))));
    assert!(matches!(guest.read(), Err(MessageReadError::AfterFailure)));
    Ok(())
}

#[test]
fn a_pause_does_not_fail_the_reader() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sent = write_guest_stream(
        agreed,
        vec![GuestSend::Message(GuestMessage::Cursor(Cursor::Text))],
    )?;
    let pieces = [Piece {
        arrives_after: Interruption::Pause,
        length: 0,
    }; 3];
    let mut reader = MessageReader::<_, GuestToHost>::new(
        FrameReader::new(PausingStream::new(&sent, &pieces)),
        agreed,
    );
    for pause in 1..=3 {
        assert!(
            matches!(reader.read(), Err(error) if error.waits_for_input()),
            "no pause {pause}"
        );
    }
    assert!(matches!(
        reader.read()?,
        Some(GuestRead::Message(GuestMessage::Cursor(Cursor::Text)))
    ));
    Ok(())
}

#[test]
fn an_element_or_an_end_between_messages_fails_in_both_directions() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let element = write_stream(&[MessagePart::Element(1_u8)])?;
    let end = write_stream(&[MessagePart::<u8>::End])?;
    let stray_frames = [
        (element, MessageReadError::ElementBetweenMessages),
        (end, MessageReadError::EndBetweenMessages),
    ];
    for (stray, error) in stray_frames {
        let guest = receive_guest_reads(&mut guest_reader(&stray, agreed));
        assert_eq!(guest.failure.as_ref(), Some(&error));
        let host = receive_host_messages(&mut MessageReader::new(
            FrameReader::new(stray.as_slice()),
            agreed,
        ));
        assert_eq!(host.failure, Some(error));
    }
    Ok(())
}

#[test]
fn a_batch_that_continues_or_finishes_a_revision_that_is_not_open_fails() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for batch in [CONTINUES, FINISHED] {
        let sent = write_stream(&[MessagePart::Head((
            SCENE_LIST,
            batch,
            scene_head().revision,
        ))])?;
        let received = receive_guest_reads(&mut guest_reader(&sent, agreed));
        assert_eq!(
            received.failure,
            Some(MessageReadError::RevisionNotOpen {
                list: GuestList::Scene
            })
        );
    }
    Ok(())
}

fn scene_revision(revision: u64, base: UpdateBase<SceneRevision>) -> SceneHead {
    SceneHead {
        revision: SceneRevision(revision),
        base,
    }
}

fn finished_scene_revision(revision: u64) -> Result<Vec<u8>, TestError> {
    Ok(write_stream(&[
        MessagePart::Head((
            SCENE_LIST,
            OPENS,
            scene_revision(revision, UpdateBase::Empty),
        )),
        MessagePart::End,
    ])?
    .into_iter()
    .chain(write_stream(&[MessagePart::Head((
        SCENE_LIST, FINISHED, revision,
    ))])?)
    .collect())
}

fn scene_update(revision: u64, base: u64) -> Result<Vec<u8>, TestError> {
    let head = scene_revision(revision, UpdateBase::Previous(SceneRevision(base)));
    Ok(write_stream(&[
        MessagePart::Head((SCENE_LIST, OPENS, head)),
        MessagePart::End,
    ])?)
}

fn assert_base_refused_and_latched(
    stream: &[u8],
    agreed: AgreedVersion,
    refusal: BaseNotFinished<ListRevision>,
) {
    let mut reader = guest_reader(stream, agreed);
    let received = receive_guest_reads(&mut reader);
    assert_eq!(
        received.failure,
        Some(MessageReadError::BaseNotFinished(refusal))
    );
    assert_eq!(reader.read().err(), Some(MessageReadError::AfterFailure));
}

#[test]
fn an_update_of_the_last_finished_revision_opens_on_top_of_it() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let stream = [finished_scene_revision(1)?, scene_update(2, 1)?].concat();
    let received = receive_guest_reads(&mut guest_reader(&stream, agreed));
    let expected = [
        ReceivedList::Opened(scene_revision(1, UpdateBase::Empty)),
        ReceivedList::BatchEnded,
        ReceivedList::Finished(SceneRevision(1)),
        ReceivedList::Opened(scene_revision(2, UpdateBase::Previous(SceneRevision(1)))),
        ReceivedList::BatchEnded,
    ];
    assert_eq!(received.failure, None);
    assert_eq!(
        received.items,
        Vec::from(expected.map(ReceivedGuestRead::Scene))
    );
    Ok(())
}

#[test]
fn an_update_before_any_revision_of_its_list_fails_and_latches() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    assert_base_refused_and_latched(
        &scene_update(1, 0)?,
        agreed,
        BaseNotFinished::NoRevision {
            base: ListRevision::Scene(SceneRevision(0)),
        },
    );
    let accessibility_update = AccessibilityHead {
        base: UpdateBase::Previous(AccessibilityRevision(1)),
        ..accessibility_head()
    };
    let stream = [
        finished_scene_revision(1)?,
        write_stream(&[MessagePart::Head((
            ACCESSIBILITY_LIST,
            OPENS,
            accessibility_update,
        ))])?,
    ]
    .concat();
    assert_base_refused_and_latched(
        &stream,
        agreed,
        BaseNotFinished::NoRevision {
            base: ListRevision::Accessibility(AccessibilityRevision(1)),
        },
    );
    Ok(())
}

#[test]
fn an_update_while_a_revision_is_open_fails_and_latches() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let open_second = write_stream(&[
        MessagePart::Head((SCENE_LIST, OPENS, scene_revision(2, UpdateBase::Empty))),
        MessagePart::End,
    ])?;
    for base in [1, 2] {
        let stream = [
            finished_scene_revision(1)?,
            open_second.clone(),
            scene_update(3, base)?,
        ]
        .concat();
        assert_base_refused_and_latched(
            &stream,
            agreed,
            BaseNotFinished::Unfinished {
                base: ListRevision::Scene(SceneRevision(base)),
                unfinished: ListRevision::Scene(SceneRevision(2)),
            },
        );
    }
    Ok(())
}

#[test]
fn an_update_of_a_revision_other_than_the_last_finished_one_fails_and_latches()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    for base in [1, 3] {
        let stream = [
            finished_scene_revision(1)?,
            finished_scene_revision(2)?,
            scene_update(3, base)?,
        ]
        .concat();
        assert_base_refused_and_latched(
            &stream,
            agreed,
            BaseNotFinished::OtherRevisionFinished {
                base: ListRevision::Scene(SceneRevision(base)),
                finished: ListRevision::Scene(SceneRevision(2)),
            },
        );
    }
    Ok(())
}

fn scene_that_draws_pixels() -> Result<SceneElement, TestError> {
    let image = Image::from_pixels(
        vec![0x5a; 2 * 2 * 4],
        PixelSize::new(2, 2),
        PixelFormat::PremultipliedSrgbRgba8,
    )?;
    let shown = ImageLeaf::fitted(image, rect(), ImageFit::Stretch, rect().size());
    Ok(SceneElement::Change(Change::Insert {
        id: SceneNodeId(1),
        parent: None,
        index: 0,
        node: Node::Leaf(Content::Image(shown)),
    }))
}

fn scene_that_grafts_a_namespace() -> SceneElement {
    SceneElement::Change(Change::SetContent {
        id: SceneNodeId(1),
        content: Content::Graft(SceneTree::ROOT),
    })
}

#[test]
fn a_scene_whose_first_element_fails_to_encode_puts_no_byte_on_the_stream_and_the_writer_goes_on()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let message = GuestMessage::Cursor(Cursor::Text);
    let only_message = write_guest_stream(agreed, vec![GuestSend::Message(message.clone())])?;
    for refused in [scene_that_draws_pixels()?, scene_that_grafts_a_namespace()] {
        let mut stream = Vec::new();
        let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
        let mut flow = ListFlow::scene();
        flow.pull(1);
        flow.replace(scene_head(), [refused].into_iter())?;
        assert!(matches!(
            flow.write_to(&mut writer),
            Err(FrameWriteError::Encode(_))
        ));
        writer.write_message(message.clone())?;
        flow.write_to(&mut writer)?;
        drop(writer);
        assert_eq!(stream, only_message);
    }
    Ok(())
}

#[test]
fn an_element_that_fails_to_encode_inside_a_batch_ends_the_batch_and_the_revision_never_finishes()
-> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sendable = scene_of_a_card_with_a_surface()?;
    let mut stream = Vec::new();
    let mut writer = MessageWriter::new(FrameWriter::new(&mut stream), agreed);
    let mut flow = ListFlow::scene();
    flow.pull(u32::MAX);
    let elements = sendable
        .clone()
        .into_iter()
        .chain([scene_that_grafts_a_namespace()]);
    flow.replace(scene_head(), elements)?;
    assert!(matches!(
        flow.write_to(&mut writer),
        Err(FrameWriteError::Encode(_))
    ));
    flow.write_to(&mut writer)?;
    writer.write_message(GuestMessage::Cursor(Cursor::Text))?;
    drop(writer);
    let mut expected: Vec<_> = whole_list(scene_head(), &sendable)
        .into_iter()
        .map(ReceivedGuestRead::Scene)
        .collect();
    expected.truncate(expected.len() - 1);
    expected.push(ReceivedGuestRead::Message(encode(&GuestMessage::Cursor(
        Cursor::Text,
    ))));
    let received = receive_guest_reads(&mut guest_reader(&stream, agreed));
    assert_eq!(received.items, expected);
    assert_eq!(received.failure, None);
    Ok(())
}

#[test]
fn host_accessibility_controls_round_trip_across_the_wire() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let sent = [
        HostMessage::Accessibility(AccessibilityControl::Activate),
        HostMessage::Accessibility(AccessibilityControl::Action(ActionRequest {
            target: NodeId(9),
            action: AccessibilityAction::SetValue(AccessibleValue::Text("hello".into())),
        })),
        HostMessage::Accessibility(AccessibilityControl::Deactivate),
    ];
    let mut stream = Vec::new();
    let mut writer = MessageWriter::<_, HostToGuest>::new(FrameWriter::new(&mut stream), agreed);
    for message in &sent {
        writer.write_message(message)?;
    }
    drop(writer);
    let mut reader =
        MessageReader::<_, HostToGuest>::new(FrameReader::new(stream.as_slice()), agreed);
    let received = receive_host_messages(&mut reader);
    assert_eq!(received.failure, None);
    assert_eq!(received.items, sent);
    Ok(())
}
