// SPDX-License-Identifier: GPL-3.0-only

use crate::{AccessibilityRevision, GuestList, SceneRevision};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

pub trait StreamedList: Copy + Serialize + DeserializeOwned {
    type Revision: Copy + Eq + Debug + Serialize + DeserializeOwned + Into<ListRevision>;
    type Element: Serialize + DeserializeOwned;

    const LIST: GuestList;

    fn revision(&self) -> Self::Revision;

    fn base(&self) -> UpdateBase<Self::Revision>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UpdateBase<Revision> {
    Empty,
    Previous(Revision),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListRevision {
    Scene(SceneRevision),
    Accessibility(AccessibilityRevision),
}

impl From<SceneRevision> for ListRevision {
    fn from(revision: SceneRevision) -> Self {
        Self::Scene(revision)
    }
}

impl From<AccessibilityRevision> for ListRevision {
    fn from(revision: AccessibilityRevision) -> Self {
        Self::Accessibility(revision)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(bound = "")]
pub(crate) enum ListHead<Head: StreamedList> {
    Opens(Head),
    Continues(Head::Revision),
    Finished(Head::Revision),
}

pub enum ListRead<Head: StreamedList> {
    Opened(Head),
    Continued(Head::Revision),
    Element(Head::Element),
    BatchEnded,
    Finished(Head::Revision),
}
