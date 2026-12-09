// SPDX-License-Identifier: GPL-3.0-only
use crate::host::GuestDetached;
use lavashell_hosting_protocol::{ListPull, ListRead, StreamedList};

pub(super) struct ArrivedList<Head: StreamedList> {
    pub(super) head: Head,
    pub(super) elements: Vec<Head::Element>,
}

pub(super) enum ListStep<Head: StreamedList> {
    Staged,
    Arrived(ArrivedList<Head>),
}

pub(in crate::host) struct ListIntake<Head: StreamedList> {
    staged: Option<ArrivedList<Head>>,
    unexpected: fn() -> GuestDetached,
}

impl<Head: StreamedList> ListIntake<Head> {
    pub(super) const fn new(unexpected: fn() -> GuestDetached) -> Self {
        Self {
            staged: None,
            unexpected,
        }
    }

    pub(in crate::host) const fn pull_whole_revisions() -> ListPull {
        ListPull {
            list: Head::LIST,
            count: u32::MAX,
        }
    }

    pub(in crate::host) const fn stop_pulling() -> ListPull {
        ListPull {
            list: Head::LIST,
            count: 0,
        }
    }

    pub(super) fn take(&mut self, read: ListRead<Head>) -> Result<ListStep<Head>, GuestDetached> {
        match read {
            ListRead::Opened(head) => {
                self.staged = Some(ArrivedList {
                    head,
                    elements: Vec::new(),
                });
                Ok(ListStep::Staged)
            }
            ListRead::Continued(_) | ListRead::BatchEnded => Ok(ListStep::Staged),
            ListRead::Element(element) => {
                let Some(staged) = &mut self.staged else {
                    return Err((self.unexpected)());
                };
                staged.elements.push(element);
                Ok(ListStep::Staged)
            }
            ListRead::Finished(_) => self
                .staged
                .take()
                .map(ListStep::Arrived)
                .ok_or_else(self.unexpected),
        }
    }
}
