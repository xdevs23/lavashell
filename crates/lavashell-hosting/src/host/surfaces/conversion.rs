// SPDX-License-Identifier: GPL-3.0-only
use crate::host::connection::{HandedBufferFd, OutgoingHostMessage};
use lavashell_draw::{ColorPrimaries, ExternalAlpha, SampledTransfer};
use lavashell_hosting_protocol::{
    GuestDevice, HostMessage, MOST_HANDED_BUFFERS, NonEmptyList, PlaneLayout, Primaries, RgbFormat,
    SurfaceAccess, SurfaceAlpha, SurfaceAnswer, SurfaceFormat, SurfaceId, SurfaceOutcome,
    SurfaceRefusal, Transfer,
};
use lavashell_platform::{
    ExportedAccess, ExportedDmaBuf, ExportedFormat, ExportedSurfaceRefusal,
    FormatModifier as PlatformFormatModifier, RenderNodeId,
};
use std::num::NonZeroU8;

pub(super) struct ExportModifierPolicy {
    pub(super) allowed_modifiers: Option<Vec<PlatformFormatModifier>>,
    pub(super) guest_render_node: Option<RenderNodeId>,
}

pub(super) fn resolve_surface_modifiers(
    access: SurfaceAccess,
    format: SurfaceFormat,
    guest_device: Option<&GuestDevice>,
) -> Result<ExportModifierPolicy, SurfaceRefusal> {
    match access {
        SurfaceAccess::Cpu => Ok(ExportModifierPolicy {
            allowed_modifiers: Some(vec![PlatformFormatModifier::LINEAR]),
            guest_render_node: None,
        }),
        SurfaceAccess::Gpu => {
            let Some(device) = guest_device else {
                return Ok(ExportModifierPolicy {
                    allowed_modifiers: Some(vec![PlatformFormatModifier::LINEAR]),
                    guest_render_node: None,
                });
            };
            let Some(supported) = device
                .formats
                .as_slice()
                .iter()
                .find(|entry| entry.format == format)
            else {
                return Err(SurfaceRefusal::UnsupportedFormat);
            };
            if supported.modifiers.is_empty() {
                return Err(SurfaceRefusal::UnsupportedFormat);
            }
            Ok(ExportModifierPolicy {
                allowed_modifiers: Some(
                    supported
                        .modifiers
                        .iter()
                        .map(|modifier| PlatformFormatModifier(modifier.0))
                        .collect(),
                ),
                guest_render_node: device.render_node.map(RenderNodeId),
            })
        }
    }
}

pub(super) fn refusal_message(surface: SurfaceId, refusal: SurfaceRefusal) -> OutgoingHostMessage {
    OutgoingHostMessage::Plain(HostMessage::Surface(SurfaceAnswer {
        surface,
        outcome: SurfaceOutcome::Refused(refusal),
    }))
}

pub(super) const fn map_refusal(refusal: ExportedSurfaceRefusal) -> SurfaceRefusal {
    match refusal {
        ExportedSurfaceRefusal::UnsupportedFormat => SurfaceRefusal::UnsupportedFormat,
        ExportedSurfaceRefusal::LargerThanDevice => SurfaceRefusal::LargerThanDevice,
        ExportedSurfaceRefusal::OutOfDeviceMemory => SurfaceRefusal::OutOfDeviceMemory,
        ExportedSurfaceRefusal::Unavailable => SurfaceRefusal::Unavailable,
    }
}

pub(super) fn build_handed_buffers(
    buffers: Vec<ExportedDmaBuf>,
    expected_count: NonZeroU8,
) -> Option<NonEmptyList<HandedBufferFd, MOST_HANDED_BUFFERS>> {
    if buffers.len() != usize::from(expected_count.get()) {
        return None;
    }
    let mut handed = Vec::with_capacity(buffers.len());
    for buffer in buffers {
        let planes: Vec<PlaneLayout> = buffer
            .planes
            .into_iter()
            .map(|plane| PlaneLayout {
                offset: plane.offset,
                row_stride: plane.row_stride,
            })
            .collect();
        let planes = NonEmptyList::try_new(planes).ok()?;
        handed.push(HandedBufferFd {
            planes,
            fd: buffer.fd,
        });
    }
    NonEmptyList::try_new(handed).ok()
}

pub(super) const fn convert_rgb_format(format: RgbFormat) -> ExportedFormat {
    match format {
        RgbFormat::Rgba8 => ExportedFormat::Rgba8,
        RgbFormat::Rgb10A2 => ExportedFormat::Rgb10A2,
        RgbFormat::RgbaF16 => ExportedFormat::RgbaF16,
    }
}

pub(super) const fn convert_access(access: SurfaceAccess) -> ExportedAccess {
    match access {
        SurfaceAccess::Cpu => ExportedAccess::Cpu,
        SurfaceAccess::Gpu => ExportedAccess::Gpu,
    }
}

pub(super) const fn convert_primaries(primaries: Primaries) -> ColorPrimaries {
    match primaries {
        Primaries::Srgb => ColorPrimaries::Srgb,
        Primaries::DisplayP3 => ColorPrimaries::DisplayP3,
        Primaries::Rec2020 => ColorPrimaries::Rec2020,
    }
}

pub(super) const fn convert_transfer(transfer: Transfer) -> SampledTransfer {
    match transfer {
        Transfer::Srgb => SampledTransfer::Srgb,
        Transfer::Linear => SampledTransfer::Linear,
        Transfer::Pq => SampledTransfer::Pq,
        Transfer::Hlg => SampledTransfer::Hlg,
    }
}

pub(super) const fn convert_alpha(alpha: SurfaceAlpha) -> ExternalAlpha {
    match alpha {
        SurfaceAlpha::Opaque => ExternalAlpha::Undefined,
        SurfaceAlpha::Premultiplied => ExternalAlpha::Premultiplied,
        SurfaceAlpha::Straight => ExternalAlpha::Straight,
    }
}
