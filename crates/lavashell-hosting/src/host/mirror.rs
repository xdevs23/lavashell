// SPDX-License-Identifier: GPL-3.0-only
use super::GuestDetached;
use super::arrival::ArrivedScene;
use lavashell_actor::Closed;
use lavashell_core::scene::tree::{Change, RebuildError, SceneTree};
use lavashell_core::scene::{ChangeSink, SinkId};
use lavashell_hosting_protocol::{SceneElement, SceneRevision, UpdateBase};
use std::mem;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct MirroredScene {
    tree: SceneTree,
    revision: Option<SceneRevision>,
    shown: Shown,
}

#[derive(Default)]
enum Shown {
    #[default]
    Nowhere,
    In {
        shown_to: SinkId,
        unshown: Vec<Change>,
    },
}

#[derive(Debug)]
pub(super) enum MirrorFrameError {
    Sink(Closed),
    Rebuild(RebuildError),
}

impl MirroredScene {
    pub(super) fn apply(&mut self, arrived: ArrivedScene) -> Result<SceneRevision, GuestDetached> {
        if let UpdateBase::Empty = arrived.base {
            self.tree = SceneTree::default();
            self.shown = Shown::Nowhere;
        }
        for element in arrived.elements {
            let change = match element {
                SceneElement::Change(change) => change,
                SceneElement::ShowSurface(placement) => {
                    return Err(GuestDetached::UnknownSurface(placement.surface));
                }
            };
            (self.tree)
                .apply_change(SceneTree::ROOT, change.clone())
                .map_err(GuestDetached::Scene)?;
            if let Shown::In { unshown, .. } = &mut self.shown {
                unshown.push(change);
            }
        }
        self.revision = Some(arrived.revision);
        Ok(arrived.revision)
    }

    pub(super) fn needs_frame(&self) -> bool {
        match &self.shown {
            Shown::Nowhere => self.revision.is_some(),
            Shown::In { unshown, .. } => !unshown.is_empty(),
        }
    }

    pub(super) fn frame_into(
        &mut self,
        sink: &mut dyn ChangeSink<Error = Closed>,
    ) -> Result<(), MirrorFrameError> {
        let id = sink.id();
        let (changes, restarted) = match &mut self.shown {
            Shown::In { shown_to, unshown } if *shown_to == id => (mem::take(unshown), false),
            Shown::In { .. } | Shown::Nowhere => {
                let rebuilding = (self.tree)
                    .rebuilding_changes(SceneTree::ROOT)
                    .map_err(MirrorFrameError::Rebuild)?;
                sink.restart().map_err(MirrorFrameError::Sink)?;
                (rebuilding, true)
            }
        };
        self.shown = Shown::In {
            shown_to: id,
            unshown: Vec::new(),
        };
        if changes.is_empty() && !restarted {
            return Ok(());
        }
        for change in changes {
            sink.change(change).map_err(MirrorFrameError::Sink)?;
        }
        sink.end_frame().map_err(MirrorFrameError::Sink)
    }
}
