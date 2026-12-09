// SPDX-License-Identifier: GPL-3.0-only
use crate::host::GuestDetached;
use crate::host::arrival::ArrivedScene;
use lavashell_hosting_protocol::{GuestList, ListPull, ListRead, SceneHead};

#[derive(Default)]
pub(super) struct SceneIntake {
    staged: Option<ArrivedScene>,
}

pub(super) enum SceneStep {
    Staged,
    Arrived(ArrivedScene),
}

impl SceneIntake {
    pub(super) fn pull_whole_revisions() -> ListPull {
        ListPull {
            list: GuestList::Scene,
            count: u32::MAX,
        }
    }

    pub(super) fn take(&mut self, read: ListRead<SceneHead>) -> Result<SceneStep, GuestDetached> {
        match read {
            ListRead::Opened(head) => {
                self.staged = Some(ArrivedScene {
                    revision: head.revision,
                    base: head.base,
                    elements: Vec::new(),
                });
                Ok(SceneStep::Staged)
            }
            ListRead::Continued(_) | ListRead::BatchEnded => Ok(SceneStep::Staged),
            ListRead::Element(element) => {
                let Some(staged) = &mut self.staged else {
                    return Err(GuestDetached::UnexpectedSceneFrame);
                };
                staged.elements.push(element);
                Ok(SceneStep::Staged)
            }
            ListRead::Finished(_) => self
                .staged
                .take()
                .map(SceneStep::Arrived)
                .ok_or(GuestDetached::UnexpectedSceneFrame),
        }
    }
}
