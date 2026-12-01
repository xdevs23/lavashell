// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::surface::SurfaceId;
use std::collections::BTreeSet;
use std::mem;

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NextFrameCallback {
    Post,
    AlreadyPosted,
    Unneeded,
}

#[derive(Debug, Default)]
pub(crate) enum DisplayFrameSchedule {
    #[default]
    Idle,
    Posted(BTreeSet<SurfaceId>),
}

impl DisplayFrameSchedule {
    pub(crate) fn request(
        &mut self,
        surfaces: impl IntoIterator<Item = SurfaceId>,
    ) -> NextFrameCallback {
        let mut arrived: BTreeSet<SurfaceId> = surfaces.into_iter().collect();
        match self {
            Self::Posted(requested) => {
                requested.append(&mut arrived);
                NextFrameCallback::AlreadyPosted
            }
            Self::Idle if arrived.is_empty() => NextFrameCallback::Unneeded,
            Self::Idle => {
                *self = Self::Posted(arrived);
                NextFrameCallback::Post
            }
        }
    }

    pub(crate) fn fire(
        &mut self,
        arrived: impl IntoIterator<Item = SurfaceId>,
    ) -> BTreeSet<SurfaceId> {
        let mut due = match mem::take(self) {
            Self::Posted(requested) => requested,
            Self::Idle => BTreeSet::new(),
        };
        due.extend(arrived);
        due
    }
}
