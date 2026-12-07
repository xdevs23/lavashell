// SPDX-License-Identifier: GPL-3.0-only

use lavashell_hosting_protocol::{
    AttachmentIndex, FormatModifier, HandedBuffer, HandedSurface, HostMessage,
    ListLengthOutsideBounds, NonEmptyList, PlaneLayout, Released, SurfaceAnswer, SurfaceId,
    SurfaceOutcome,
};
use std::num::NonZeroU32;

pub fn handed_buffers(
    surface: u64,
    memory: impl IntoIterator<Item = u64>,
) -> Result<HostMessage, ListLengthOutsideBounds> {
    let plane = PlaneLayout {
        offset: 0,
        row_stride: NonZeroU32::MIN.saturating_add(2047),
    };
    let buffers = (memory.into_iter())
        .map(|memory| {
            Ok(HandedBuffer {
                memory: AttachmentIndex(memory),
                planes: NonEmptyList::try_new(vec![plane])?,
            })
        })
        .collect::<Result<_, _>>()?;
    Ok(HostMessage::Surface(SurfaceAnswer {
        surface: SurfaceId(surface),
        outcome: SurfaceOutcome::Handed(HandedSurface::Buffers {
            modifier: FormatModifier(0),
            buffers: NonEmptyList::try_new(buffers)?,
        }),
    }))
}

pub fn released(surface: u64, after: Option<u64>) -> HostMessage {
    HostMessage::Released(Released {
        surface: SurfaceId(surface),
        buffer: 0,
        after: after.map(AttachmentIndex),
    })
}
