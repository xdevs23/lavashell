// SPDX-License-Identifier: GPL-3.0-only

use crate::guest_script::update_base;
use crate::surface_seeds::NextAttachment;
use crate::{AccessibilityChangeSeed, GuestStep, SceneElementSeed, ScriptError};
use lavashell_core::ui::NodeId;
use lavashell_hosting_protocol::{
    AccessibilityChange, AccessibilityHead, AccessibilityRevision, AgreedVersion, BaseNotFinished,
    FrameWriter, GuestList, GuestToHost, ListFlow, MessageWriter, SceneElement, SceneHead,
    SceneRevision, StreamedList, UpdateBase,
};
use lavashell_test_frame_streams::{Encoded, ReceivedGuestRead, ReceivedList, encode};
use std::fmt::Debug;
use std::iter;
use std::num::TryFromIntError;
use std::vec;

pub type Replaced = Result<(), BaseNotFinished<u64>>;

pub struct WrittenGuest {
    pub stream: Vec<u8>,
    messages: Vec<Encoded>,
    scene: WrittenList,
    accessibility: WrittenList,
}

#[derive(Default)]
struct WrittenList {
    pulled: u32,
    revisions: Vec<WrittenRevision>,
}

struct WrittenRevision {
    elements: Vec<Encoded>,
    most_pulled: u32,
}

#[derive(Debug, Default, PartialEq)]
pub struct ArrivedRevision {
    opened: bool,
    elements: Vec<Encoded>,
    finished: bool,
}

impl WrittenRevision {
    fn sent(&self) -> usize {
        usize::try_from(self.most_pulled).map_or(self.elements.len(), |pulled| {
            pulled.min(self.elements.len())
        })
    }

    const fn opened(&self) -> bool {
        self.most_pulled > 0
    }

    fn finished(&self) -> bool {
        self.opened() && self.sent() == self.elements.len()
    }

    fn arrival(&self) -> ArrivedRevision {
        ArrivedRevision {
            opened: self.opened(),
            elements: self.elements[..self.sent()].to_vec(),
            finished: self.finished(),
        }
    }
}

impl WrittenList {
    fn next_revision(&self) -> Result<u64, TryFromIntError> {
        u64::try_from(self.revisions.len())
    }

    fn expected_replace(&self, base: UpdateBase<u64>) -> Result<Replaced, TryFromIntError> {
        let UpdateBase::Previous(base) = base else {
            return Ok(Ok(()));
        };
        let Some((seen_number, seen)) =
            (self.revisions.iter().enumerate().rev()).find(|(_, revision)| revision.opened())
        else {
            return Ok(Err(BaseNotFinished::NoRevision { base }));
        };
        let seen_revision = u64::try_from(seen_number)?;
        Ok(if !seen.finished() {
            Err(BaseNotFinished::Unfinished {
                base,
                unfinished: seen_revision,
            })
        } else if base == seen_revision {
            Ok(())
        } else {
            Err(BaseNotFinished::OtherRevisionFinished {
                base,
                finished: seen_revision,
            })
        })
    }

    fn replace(
        &mut self,
        list: GuestList,
        base: UpdateBase<u64>,
        replaced: Replaced,
        elements: Vec<Encoded>,
    ) -> Result<(), ScriptError> {
        let expected = self.expected_replace(base)?;
        if replaced != expected {
            return Err(ScriptError::BaseVerdict {
                list,
                expected,
                replaced,
            });
        }
        if replaced.is_ok() {
            self.revisions.push(WrittenRevision {
                elements,
                most_pulled: self.pulled,
            });
        }
        Ok(())
    }

    fn pull(&mut self, count: u32) {
        self.pulled = count;
        if let Some(current) = self.revisions.last_mut() {
            current.most_pulled = current.most_pulled.max(count);
        }
    }

    fn expected_arrivals(&self) -> Vec<ArrivedRevision> {
        self.revisions
            .iter()
            .map(WrittenRevision::arrival)
            .collect()
    }
}

fn numbered<Revision: Debug>(
    replaced: Result<(), BaseNotFinished<Revision>>,
    number: fn(Revision) -> u64,
) -> Replaced {
    replaced.map_err(|refused| refused.map(number))
}

fn revision_base<Revision>(
    base: UpdateBase<u64>,
    revision: fn(u64) -> Revision,
) -> UpdateBase<Revision> {
    match base {
        UpdateBase::Empty => UpdateBase::Empty,
        UpdateBase::Previous(number) => UpdateBase::Previous(revision(number)),
    }
}

pub fn write_guest(
    agreed: AgreedVersion,
    steps: &[GuestStep],
) -> Result<WrittenGuest, ScriptError> {
    let mut stream = Vec::new();
    let mut writer = MessageWriter::<_, GuestToHost>::new(FrameWriter::new(&mut stream), agreed);
    let mut scene_flow = ListFlow::<SceneHead, vec::IntoIter<SceneElement>>::scene();
    let mut accessibility_flow =
        ListFlow::<AccessibilityHead, vec::IntoIter<AccessibilityChange>>::accessibility();
    let mut messages = Vec::new();
    let mut scene = WrittenList::default();
    let mut accessibility = WrittenList::default();
    let mut next_attachment = NextAttachment::FIRST;
    for step in steps {
        match step {
            GuestStep::Message(seed) => {
                if let Some(message) = seed.message(next_attachment)
                    && let Some(after) = next_attachment.after(message.attachments())
                {
                    next_attachment = after;
                    messages.push(encode(&message));
                    writer.write_message(message)?;
                }
            }
            GuestStep::ReplaceScene { base, elements } => {
                let next_revision = scene.next_revision()?;
                let base = update_base(*base, next_revision);
                let elements: Vec<_> = elements
                    .iter()
                    .filter_map(SceneElementSeed::element)
                    .collect();
                let encoded = elements.iter().map(encode).collect();
                let head = SceneHead {
                    revision: SceneRevision(next_revision),
                    base: revision_base(base, SceneRevision),
                };
                let replaced =
                    numbered(scene_flow.replace(head, elements.into_iter()), |revision| {
                        revision.0
                    });
                scene.replace(GuestList::Scene, base, replaced, encoded)?;
            }
            GuestStep::ReplaceAccessibility { base, changes } => {
                let next_revision = accessibility.next_revision()?;
                let base = update_base(*base, next_revision);
                let changes: Vec<_> = (changes.iter())
                    .filter_map(AccessibilityChangeSeed::change)
                    .collect();
                let encoded = changes.iter().map(encode).collect();
                let head = AccessibilityHead {
                    revision: AccessibilityRevision(next_revision),
                    base: revision_base(base, AccessibilityRevision),
                    root: NodeId::ROOT,
                    focus: None,
                };
                let replaced = numbered(
                    accessibility_flow.replace(head, changes.into_iter()),
                    |revision| revision.0,
                );
                accessibility.replace(GuestList::Accessibility, base, replaced, encoded)?;
            }
            GuestStep::PullScene(count) => {
                scene.pull(*count);
                scene_flow.pull(*count);
            }
            GuestStep::PullAccessibility(count) => {
                accessibility.pull(*count);
                accessibility_flow.pull(*count);
            }
        }
        scene_flow.write_to(&mut writer)?;
        accessibility_flow.write_to(&mut writer)?;
    }
    drop(writer);
    Ok(WrittenGuest {
        stream,
        messages,
        scene,
        accessibility,
    })
}

struct ArrivedList {
    revisions: Vec<ArrivedRevision>,
    open: Option<usize>,
}

impl ArrivedList {
    fn new(written: &WrittenList) -> Self {
        Self {
            revisions: iter::repeat_with(ArrivedRevision::default)
                .take(written.revisions.len())
                .collect(),
            open: None,
        }
    }

    fn follow<Head: StreamedList>(
        &mut self,
        read: ReceivedList<Head>,
        revision_number: fn(Head::Revision) -> u64,
    ) -> Result<(), UnwrittenRevision> {
        let index = |revision| usize::try_from(revision_number(revision)).ok();
        let named = match &read {
            ReceivedList::Opened(head) => index(head.revision()),
            ReceivedList::Continued(revision) | ReceivedList::Finished(revision) => {
                index(*revision)
            }
            ReceivedList::Element(_) | ReceivedList::BatchEnded => self.open,
        };
        let arrived = named
            .filter(|named| matches!(read, ReceivedList::Opened(_)) || self.open == Some(*named))
            .and_then(|named| self.revisions.get_mut(named))
            .ok_or(UnwrittenRevision)?;
        match read {
            ReceivedList::Opened(_) => {
                arrived.opened = true;
                self.open = named;
            }
            ReceivedList::Element(element) => arrived.elements.push(element),
            ReceivedList::Finished(_) => {
                arrived.finished = true;
                self.open = None;
            }
            ReceivedList::Continued(_) | ReceivedList::BatchEnded => {}
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
pub struct UnwrittenRevision;

impl WrittenGuest {
    pub fn assert_arrived(&self, reads: Vec<ReceivedGuestRead>) {
        let mut messages = Vec::new();
        let mut scene = ArrivedList::new(&self.scene);
        let mut accessibility = ArrivedList::new(&self.accessibility);
        for read in reads {
            match read {
                ReceivedGuestRead::Message(message) => messages.push(message),
                ReceivedGuestRead::Scene(read) => {
                    assert_eq!(scene.follow(read, |revision| revision.0), Ok(()));
                }
                ReceivedGuestRead::Accessibility(read) => {
                    assert_eq!(accessibility.follow(read, |revision| revision.0), Ok(()));
                }
            }
        }
        assert_eq!(messages, self.messages);
        assert_eq!(scene.revisions, self.scene.expected_arrivals());
        assert_eq!(
            accessibility.revisions,
            self.accessibility.expected_arrivals()
        );
    }
}
