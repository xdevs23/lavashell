// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_core::scene::tree::{Change, SceneNodeId, Slot, SlotChange};
use lavashell_core::view::Cursor;
use lavashell_hosting_protocol::{
    AgreedVersion, BaseNotFinished, FrameReader, FrameWriteError, FrameWriter, GuestMessage,
    GuestToHost, HandshakeError, ListFlow, MessageReader, MessageWriteError, MessageWriter,
    SceneElement, SceneHead, SceneRevision, UpdateBase,
};
use lavashell_test_frame_streams::{
    ReceivedGuestRead, ReceivedList, agree_in_memory, encode, receive_guest_reads,
};
use std::ops::Range;
use std::vec;

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error(transparent)]
    Handshake(#[from] HandshakeError),
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    Base(#[from] BaseNotFinished<SceneRevision>),
}

type SceneFlow = ListFlow<SceneHead, vec::IntoIter<SceneElement>>;

type StreamWriter<'stream> = MessageWriter<&'stream mut Vec<u8>, GuestToHost>;

fn head(revision: u64) -> SceneHead {
    SceneHead {
        revision: SceneRevision(revision),
        base: UpdateBase::Empty,
    }
}

fn update(revision: u64, base: u64) -> SceneHead {
    SceneHead {
        revision: SceneRevision(revision),
        base: UpdateBase::Previous(SceneRevision(base)),
    }
}

fn removals(ids: Range<u64>) -> Vec<SceneElement> {
    ids.map(|id| {
        SceneElement::Change(Change::Remove {
            id: SceneNodeId(id),
        })
    })
    .collect()
}

fn scene(read: ReceivedList<SceneHead>) -> ReceivedGuestRead {
    ReceivedGuestRead::Scene(read)
}

fn elements(ids: Range<u64>) -> Vec<ReceivedGuestRead> {
    removals(ids)
        .iter()
        .map(|element| scene(ReceivedList::Element(encode(element))))
        .collect()
}

fn batch(opening: ReceivedList<SceneHead>, ids: Range<u64>) -> Vec<ReceivedGuestRead> {
    [scene(opening)]
        .into_iter()
        .chain(elements(ids))
        .chain([scene(ReceivedList::BatchEnded)])
        .collect()
}

struct Guest {
    agreed: AgreedVersion,
    flow: SceneFlow,
    stream: Vec<u8>,
    received: usize,
}

impl Guest {
    fn new() -> Result<Self, TestError> {
        Ok(Self {
            agreed: agree_in_memory()?,
            flow: ListFlow::scene(),
            stream: Vec::new(),
            received: 0,
        })
    }

    fn write(
        &mut self,
        write: impl for<'stream> FnOnce(
            &mut SceneFlow,
            &mut StreamWriter<'stream>,
        ) -> Result<(), MessageWriteError>,
    ) -> Result<Vec<ReceivedGuestRead>, TestError> {
        let mut writer = MessageWriter::new(FrameWriter::new(&mut self.stream), self.agreed);
        write(&mut self.flow, &mut writer)?;
        drop(writer);
        Ok(self.receive_new())
    }

    fn write_flow(&mut self) -> Result<Vec<ReceivedGuestRead>, TestError> {
        let mut writer = MessageWriter::new(FrameWriter::new(&mut self.stream), self.agreed);
        self.flow.write_to(&mut writer)?;
        drop(writer);
        Ok(self.receive_new())
    }

    fn receive_new(&mut self) -> Vec<ReceivedGuestRead> {
        let mut received = receive_guest_reads(&mut MessageReader::new(
            FrameReader::new(self.stream.as_slice()),
            self.agreed,
        ));
        assert_eq!(received.failure, None);
        let newly_received = received.items.split_off(self.received);
        self.received = received.items.len() + newly_received.len();
        newly_received
    }
}

#[test]
fn a_ready_revision_crosses_the_wire_only_as_far_as_the_host_pulled_it() -> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.replace(head(1), removals(0..10).into_iter())?;
    assert_eq!(guest.write_flow()?, []);
    guest.flow.pull(3);
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(1)), 0..3)
    );
    assert_eq!(guest.write_flow()?, []);
    guest.flow.pull(6);
    let continued = batch(ReceivedList::Continued(SceneRevision(1)), 3..6);
    assert_eq!(guest.write_flow()?, continued);
    guest.flow.pull(2);
    assert_eq!(guest.write_flow()?, []);
    Ok(())
}

#[test]
fn the_end_of_a_revision_is_sent_once_the_pull_reaches_it() -> Result<(), TestError> {
    let mut guest = Guest::new()?;
    assert!(!guest.flow.has_unsent_revision());
    guest.flow.replace(head(1), removals(0..4).into_iter())?;
    guest.flow.pull(3);
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(1)), 0..3)
    );
    assert!(guest.flow.has_unsent_revision());
    guest.flow.pull(10);
    let mut last = batch(ReceivedList::Continued(SceneRevision(1)), 3..4);
    last.push(scene(ReceivedList::Finished(SceneRevision(1))));
    assert_eq!(guest.write_flow()?, last);
    assert!(!guest.flow.has_unsent_revision());
    assert_eq!(guest.write_flow()?, []);
    Ok(())
}

#[test]
fn a_pull_that_covers_exactly_the_last_element_also_finishes_the_revision() -> Result<(), TestError>
{
    let mut guest = Guest::new()?;
    guest.flow.pull(3);
    guest.flow.replace(head(1), removals(0..3).into_iter())?;
    let mut whole = batch(ReceivedList::Opened(head(1)), 0..3);
    whole.push(scene(ReceivedList::Finished(SceneRevision(1))));
    assert_eq!(guest.write_flow()?, whole);
    Ok(())
}

#[test]
fn a_newer_revision_supersedes_a_partly_sent_one_and_opens_as_far_as_the_host_pulled()
-> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.pull(3);
    guest.flow.replace(head(1), removals(0..10).into_iter())?;
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(1)), 0..3)
    );
    guest.flow.replace(head(2), removals(20..30).into_iter())?;
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(2)), 20..23)
    );
    Ok(())
}

#[test]
fn messages_cross_the_wire_between_the_batches_of_a_list() -> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.pull(2);
    guest.flow.replace(head(1), removals(0..5).into_iter())?;
    let received = guest.write(|flow, writer| {
        flow.write_to(writer)?;
        writer.write_message(GuestMessage::Cursor(Cursor::Text))?;
        flow.pull(4);
        Ok(flow.write_to(writer)?)
    })?;
    let expected: Vec<_> = batch(ReceivedList::Opened(head(1)), 0..2)
        .into_iter()
        .chain([ReceivedGuestRead::Message(encode(&GuestMessage::Cursor(
            Cursor::Text,
        )))])
        .chain(batch(ReceivedList::Continued(SceneRevision(1)), 2..4))
        .collect();
    assert_eq!(received, expected);
    Ok(())
}

#[test]
fn a_revision_without_elements_opens_and_finishes_once_the_host_pulls() -> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.replace(head(4), Vec::new().into_iter())?;
    assert_eq!(guest.write_flow()?, []);
    guest.flow.pull(1);
    let mut empty = batch(ReceivedList::Opened(head(4)), 0..0);
    empty.push(scene(ReceivedList::Finished(SceneRevision(4))));
    assert_eq!(guest.write_flow()?, empty);
    Ok(())
}

#[test]
fn an_update_of_the_previous_revision_is_refused_before_any_revision() -> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.pull(10);
    assert_eq!(
        guest.flow.replace(update(1, 0), removals(0..2).into_iter()),
        Err(BaseNotFinished::NoRevision {
            base: SceneRevision(0)
        })
    );
    assert_eq!(guest.write_flow()?, []);
    Ok(())
}

#[test]
fn an_update_of_a_revision_whose_end_has_not_reached_the_stream_is_refused_and_that_revision_goes_on()
-> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.replace(head(1), removals(0..4).into_iter())?;
    assert_eq!(
        guest
            .flow
            .replace(update(2, 1), removals(10..12).into_iter()),
        Err(BaseNotFinished::NoRevision {
            base: SceneRevision(1)
        })
    );
    guest.flow.pull(2);
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(1)), 0..2)
    );
    assert_eq!(
        guest
            .flow
            .replace(update(2, 1), removals(10..12).into_iter()),
        Err(BaseNotFinished::Unfinished {
            base: SceneRevision(1),
            unfinished: SceneRevision(1),
        })
    );
    guest.flow.pull(4);
    let mut rest = batch(ReceivedList::Continued(SceneRevision(1)), 2..4);
    rest.push(scene(ReceivedList::Finished(SceneRevision(1))));
    assert_eq!(guest.write_flow()?, rest);
    Ok(())
}

fn finished_first_revision() -> Result<Guest, TestError> {
    let mut guest = Guest::new()?;
    guest.flow.pull(10);
    guest.flow.replace(head(1), removals(0..2).into_iter())?;
    let mut finished = batch(ReceivedList::Opened(head(1)), 0..2);
    finished.push(scene(ReceivedList::Finished(SceneRevision(1))));
    assert_eq!(guest.write_flow()?, finished);
    Ok(guest)
}

fn whole_update(revision: u64, base: u64, ids: Range<u64>) -> Vec<ReceivedGuestRead> {
    let mut whole = batch(ReceivedList::Opened(update(revision, base)), ids);
    whole.push(scene(ReceivedList::Finished(SceneRevision(revision))));
    whole
}

#[test]
fn an_update_of_a_finished_revision_opens_on_top_of_it() -> Result<(), TestError> {
    let mut guest = finished_first_revision()?;
    guest
        .flow
        .replace(update(2, 1), removals(5..6).into_iter())?;
    assert_eq!(guest.write_flow()?, whole_update(2, 1, 5..6));
    Ok(())
}

#[test]
fn updates_replaced_before_any_of_them_is_written_all_build_on_the_last_finished_revision()
-> Result<(), TestError> {
    let mut guest = finished_first_revision()?;
    guest
        .flow
        .replace(update(2, 1), removals(5..6).into_iter())?;
    guest
        .flow
        .replace(update(3, 1), removals(7..8).into_iter())?;
    assert_eq!(guest.write_flow()?, whole_update(3, 1, 7..8));
    Ok(())
}

#[test]
fn an_update_the_host_has_not_pulled_yet_can_be_replaced_by_another_update_of_the_same_revision()
-> Result<(), TestError> {
    let mut guest = finished_first_revision()?;
    guest.flow.pull(0);
    guest
        .flow
        .replace(update(2, 1), removals(5..6).into_iter())?;
    assert_eq!(guest.write_flow()?, []);
    guest
        .flow
        .replace(update(3, 1), removals(7..8).into_iter())?;
    guest.flow.pull(10);
    assert_eq!(guest.write_flow()?, whole_update(3, 1, 7..8));
    Ok(())
}

#[test]
fn an_update_whose_first_element_fails_to_encode_leaves_the_last_finished_revision_as_the_base()
-> Result<(), TestError> {
    let mut guest = finished_first_revision()?;
    let not_a_number = SceneElement::Change(Change::SetSlot {
        id: SceneNodeId(1),
        slot: SlotChange::Opacity(Slot::Value(f64::NAN)),
    });
    guest
        .flow
        .replace(update(2, 1), vec![not_a_number].into_iter())?;
    let received = guest.write(|flow, writer| {
        assert!(matches!(
            flow.write_to(writer),
            Err(FrameWriteError::Refused(_))
        ));
        Ok(())
    })?;
    assert_eq!(received, []);
    guest
        .flow
        .replace(update(3, 1), removals(7..8).into_iter())?;
    assert_eq!(guest.write_flow()?, whole_update(3, 1, 7..8));
    Ok(())
}

#[test]
fn an_update_of_the_last_finished_revision_is_refused_while_a_newer_revision_is_unfinished()
-> Result<(), TestError> {
    let mut guest = finished_first_revision()?;
    guest.flow.replace(head(2), removals(0..20).into_iter())?;
    assert_eq!(
        guest.write_flow()?,
        batch(ReceivedList::Opened(head(2)), 0..10)
    );
    guest.flow.replace(head(3), removals(0..20).into_iter())?;
    assert_eq!(
        guest.flow.replace(update(4, 1), removals(0..1).into_iter()),
        Err(BaseNotFinished::Unfinished {
            base: SceneRevision(1),
            unfinished: SceneRevision(2)
        })
    );
    Ok(())
}

#[test]
fn an_update_of_a_finished_revision_other_than_the_last_finished_one_is_refused()
-> Result<(), TestError> {
    let mut guest = Guest::new()?;
    guest.flow.pull(10);
    for revision in 1..=2 {
        guest
            .flow
            .replace(head(revision), removals(0..1).into_iter())?;
        let mut finished = batch(ReceivedList::Opened(head(revision)), 0..1);
        finished.push(scene(ReceivedList::Finished(SceneRevision(revision))));
        assert_eq!(guest.write_flow()?, finished);
    }
    for base in [1, 3] {
        assert_eq!(
            guest
                .flow
                .replace(update(3, base), removals(0..1).into_iter()),
            Err(BaseNotFinished::OtherRevisionFinished {
                base: SceneRevision(base),
                finished: SceneRevision(2)
            })
        );
    }
    assert_eq!(guest.write_flow()?, []);
    Ok(())
}
