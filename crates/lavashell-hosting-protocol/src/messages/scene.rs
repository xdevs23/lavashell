// SPDX-License-Identifier: GPL-3.0-only

use crate::{GuestList, PictureId, StreamedList, UpdateBase};
use lavashell_core::geometry::FiniteRect;
use lavashell_core::scene::tree::{Change, SceneNodeId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SceneRevision(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneHead {
    pub revision: SceneRevision,
    pub base: UpdateBase<SceneRevision>,
}

impl StreamedList for SceneHead {
    type Revision = SceneRevision;
    type Element = SceneElement;

    const LIST: GuestList = GuestList::Scene;

    fn revision(&self) -> SceneRevision {
        self.revision
    }

    fn base(&self) -> UpdateBase<SceneRevision> {
        self.base
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PicturePlacement {
    pub leaf: SceneNodeId,
    pub picture: PictureId,
    pub destination: FiniteRect,
    pub frame: FiniteRect,
}

#[derive(Clone, Serialize, Deserialize)]
pub enum SceneElement {
    Change(Change),
    ShowPicture(PicturePlacement),
}
