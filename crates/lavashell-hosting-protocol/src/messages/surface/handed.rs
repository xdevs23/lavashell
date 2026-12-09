// SPDX-License-Identifier: GPL-3.0-only

use crate::{AttachmentIndex, NonEmptyList, SurfaceId};
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU8, NonZeroU32};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FormatModifier(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaneLayout {
    pub offset: u64,
    pub row_stride: NonZeroU32,
}

// https://github.com/torvalds/linux/blob/v7.2/include/uapi/drm/drm_mode.h
pub const MOST_BUFFER_PLANES: usize = 4;

pub const MOST_HANDED_BUFFERS: usize = NonZeroU8::MAX.get() as usize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandedBuffer {
    pub memory: AttachmentIndex,
    pub planes: NonEmptyList<PlaneLayout, MOST_BUFFER_PLANES>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandedSurface {
    Buffers {
        modifier: FormatModifier,
        buffers: NonEmptyList<HandedBuffer, MOST_HANDED_BUFFERS>,
    },
    Queue,
}

impl HandedSurface {
    pub(crate) const MOST_ATTACHMENTS: usize = MOST_HANDED_BUFFERS;

    pub(crate) fn attachments(&self) -> impl Iterator<Item = AttachmentIndex> + '_ {
        let buffers = match self {
            Self::Buffers { buffers, .. } => buffers.as_slice(),
            Self::Queue => &[],
        };
        buffers.iter().map(|buffer| buffer.memory)
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum SurfaceRefusal {
        UnsupportedFormat,
        LargerThanDevice,
        OutOfDeviceMemory,
        Unavailable,
    }

    pub const ALL;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceOutcome {
    Handed(HandedSurface),
    Refused(SurfaceRefusal),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceAnswer {
    pub surface: SurfaceId,
    pub outcome: SurfaceOutcome,
}

impl SurfaceAnswer {
    pub(crate) const MOST_ATTACHMENTS: usize = HandedSurface::MOST_ATTACHMENTS;

    pub(crate) fn attachments(&self) -> impl Iterator<Item = AttachmentIndex> + '_ {
        let handed = match &self.outcome {
            SurfaceOutcome::Handed(handed) => Some(handed),
            SurfaceOutcome::Refused(_) => None,
        };
        handed.into_iter().flat_map(HandedSurface::attachments)
    }
}
