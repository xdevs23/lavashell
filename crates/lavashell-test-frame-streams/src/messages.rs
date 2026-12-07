// SPDX-License-Identifier: GPL-3.0-only

use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityHead, AccessibilityRevision, AgreedVersion, BaseNotFinished,
    FrameReader, FrameWriteError, FrameWriter, GuestHello, GuestMessage, GuestRead, GuestToHost,
    HandshakeError, HelloReader, HostMessage, HostToGuest, ListFlow, ListRead, MessageReadError,
    MessageReader, MessageWriteError, MessageWriter, SceneElement, SceneHead, SceneRevision,
    StreamedList,
};
use serde::Serialize;
use std::io::{self, BufRead};
use std::vec;

pub fn agree_in_memory() -> Result<AgreedVersion, HandshakeError> {
    let mut hello = Vec::new();
    GuestHello::CURRENT.write_to(&mut FrameWriter::new(&mut hello))?;
    let mut answer = FrameWriter::new(io::sink());
    HelloReader::new(FrameReader::new(hello.as_slice()))
        .read_guest_hello()?
        .answer(&mut answer)
}

pub type Encoded = Result<Vec<u8>, postcard::Error>;

pub fn encode(value: &impl Serialize) -> Encoded {
    postcard::to_allocvec(value)
}

#[derive(Debug, PartialEq)]
pub enum ReceivedList<Head: StreamedList> {
    Opened(Head),
    Continued(Head::Revision),
    Element(Encoded),
    BatchEnded,
    Finished(Head::Revision),
}

impl<Head: StreamedList> From<ListRead<Head>> for ReceivedList<Head> {
    fn from(read: ListRead<Head>) -> Self {
        match read {
            ListRead::Opened(head) => Self::Opened(head),
            ListRead::Continued(revision) => Self::Continued(revision),
            ListRead::Element(element) => Self::Element(encode(&element)),
            ListRead::BatchEnded => Self::BatchEnded,
            ListRead::Finished(revision) => Self::Finished(revision),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum ReceivedGuestRead {
    Message(Encoded),
    Scene(ReceivedList<SceneHead>),
    Accessibility(ReceivedList<AccessibilityHead>),
}

impl From<GuestRead> for ReceivedGuestRead {
    fn from(read: GuestRead) -> Self {
        match read {
            GuestRead::Message(message) => Self::Message(encode(&message)),
            GuestRead::Scene(read) => Self::Scene(read.into()),
            GuestRead::Accessibility(read) => Self::Accessibility(read.into()),
        }
    }
}

pub fn whole_list<Head: StreamedList>(
    head: Head,
    elements: &[Head::Element],
) -> Vec<ReceivedList<Head>> {
    let opened = ReceivedList::Opened(head);
    let elements = elements
        .iter()
        .map(|element| ReceivedList::Element(encode(element)));
    let ends = [
        ReceivedList::BatchEnded,
        ReceivedList::Finished(head.revision()),
    ];
    [opened].into_iter().chain(elements).chain(ends).collect()
}

#[derive(Debug, PartialEq)]
pub struct Received<Item> {
    pub items: Vec<Item>,
    pub failure: Option<MessageReadError>,
}

pub fn receive_guest_reads(
    reader: &mut MessageReader<impl BufRead, GuestToHost>,
) -> Received<ReceivedGuestRead> {
    receive_after_pauses(|| reader.read().map(|read| read.map(ReceivedGuestRead::from)))
}

pub fn receive_host_messages(
    reader: &mut MessageReader<impl BufRead, HostToGuest>,
) -> Received<HostMessage> {
    receive_after_pauses(|| reader.read())
}

fn receive_after_pauses<Item>(
    mut read: impl FnMut() -> Result<Option<Item>, MessageReadError>,
) -> Received<Item> {
    let mut items = Vec::new();
    loop {
        match read() {
            Err(error) if error.waits_for_input() => {}
            Err(error) => {
                return Received {
                    items,
                    failure: Some(error),
                };
            }
            Ok(None) => {
                return Received {
                    items,
                    failure: None,
                };
            }
            Ok(Some(item)) => items.push(item),
        }
    }
}

pub enum GuestSend {
    Message(GuestMessage),
    Scene(SceneHead, Vec<SceneElement>),
    Accessibility(AccessibilityHead, Vec<AccessibilityChange>),
}

#[derive(Debug, thiserror::Error)]
pub enum GuestStreamError {
    #[error(transparent)]
    Write(#[from] FrameWriteError),
    #[error(transparent)]
    Message(#[from] MessageWriteError),
    #[error(transparent)]
    SceneBase(#[from] BaseNotFinished<SceneRevision>),
    #[error(transparent)]
    AccessibilityBase(#[from] BaseNotFinished<AccessibilityRevision>),
}

pub fn write_guest_stream(
    agreed: AgreedVersion,
    sends: Vec<GuestSend>,
) -> Result<Vec<u8>, GuestStreamError> {
    let mut stream = Vec::new();
    let mut writer = MessageWriter::<_, GuestToHost>::new(FrameWriter::new(&mut stream), agreed);
    let mut scene = ListFlow::<SceneHead, vec::IntoIter<SceneElement>>::scene();
    let mut accessibility =
        ListFlow::<AccessibilityHead, vec::IntoIter<AccessibilityChange>>::accessibility();
    scene.pull(u32::MAX);
    accessibility.pull(u32::MAX);
    for send in sends {
        match send {
            GuestSend::Message(message) => writer.write_message(message)?,
            GuestSend::Scene(head, elements) => {
                scene.replace(head, elements.into_iter())?;
                scene.write_to(&mut writer)?;
            }
            GuestSend::Accessibility(head, changes) => {
                accessibility.replace(head, changes.into_iter())?;
                accessibility.write_to(&mut writer)?;
            }
        }
    }
    drop(writer);
    Ok(stream)
}
