// SPDX-License-Identifier: GPL-3.0-only
use crate::scheduler::FrameSequence;
use lavashell_actor::{Frame, Merge, MergeEffect};
use lavashell_core::scene::tree::{ApplyError, Change, ChangeEffect, ChangeKey, NamespaceId};
use lavashell_core::scene::{ChangeSink, SceneBuilder};
use lavashell_core::surface::{SurfaceChange, SurfaceField};

pub(crate) enum SceneItem {
    Scene(SceneChange),
    Surface(SurfaceChange),
}

pub(crate) enum SceneChange {
    Root(Change),
    CreateNamespace(NamespaceId),
    Grafted(NamespaceId, Change),
    ClearNamespace(NamespaceId),
    RemoveNamespace(NamespaceId),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SceneKey {
    Change(ChangeKey),
    Surface(SurfaceField),
}

pub(crate) type SceneFrame = Frame<SceneItem, FrameSequence>;

impl Merge for SceneItem {
    type Key = SceneKey;

    fn effect(&self) -> MergeEffect<SceneKey> {
        match self {
            Self::Scene(SceneChange::Root(change)) => match change.effect() {
                ChangeEffect::Overwrites(key) => MergeEffect::Overwrites(SceneKey::Change(key)),
                ChangeEffect::BuildsOn => MergeEffect::Appends,
                ChangeEffect::Fences(key) => MergeEffect::Fences(SceneKey::Change(key)),
            },
            Self::Scene(
                SceneChange::CreateNamespace(_)
                | SceneChange::Grafted(..)
                | SceneChange::ClearNamespace(_)
                | SceneChange::RemoveNamespace(_),
            ) => MergeEffect::Appends,
            Self::Surface(change) => MergeEffect::Overwrites(SceneKey::Surface(change.field())),
        }
    }
}

impl SceneChange {
    pub(crate) fn apply(self, builder: &mut SceneBuilder) -> Result<(), ApplyError> {
        match self {
            Self::Root(change) => builder.change(change),
            Self::CreateNamespace(namespace) => builder.create_namespace(namespace),
            Self::Grafted(namespace, change) => builder.grafted(namespace)?.change(change),
            Self::ClearNamespace(namespace) => builder.grafted(namespace)?.restart(),
            Self::RemoveNamespace(namespace) => builder.remove_namespace(namespace),
        }
    }
}
