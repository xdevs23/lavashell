// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    HEAD, SIXTY_HERTZ_BYTES, TestError, frame, guest_bytes, host_bytes, non_zero, payload,
    sixty_hertz,
};
use lavashell_hosting_protocol::{
    AttachmentIndex, ColorEncoding, FixedRate, FormatModifier, GuestDevice, GuestMessage,
    HandedBuffer, HandedSurface, HostMessage, NonEmptyList, PlaneLayout, Primaries, RecolorSurface,
    RefreshConfig, Released, RgbFormat, SupportedFormat, SupportedFormats, SurfaceAccess,
    SurfaceAlpha, SurfaceAnswer, SurfaceColor, SurfaceFormat, SurfaceId, SurfaceOutcome,
    SurfacePixels, SurfaceRefusal, SurfaceRequest, SurfaceSize, Transfer, YcbcrEncoding,
    YcbcrFormat, YcbcrModel, YcbcrRange,
};
use lavashell_test_frame_streams::agree_in_memory;
use std::num::NonZeroU8;

#[test]
fn guest_surface_messages_of_the_first_version_keep_their_bytes() -> Result<(), TestError> {
    let agreed = agree_in_memory()?;
    let device = GuestMessage::Device(GuestDevice {
        render_node: Some(300),
        formats: SupportedFormats::try_new([
            SupportedFormat {
                format: SurfaceFormat::Rgb(RgbFormat::Rgba8),
                modifiers: vec![FormatModifier(0), FormatModifier((1 << 56) | 1)],
            },
            SupportedFormat {
                format: SurfaceFormat::Ycbcr(YcbcrFormat::P010),
                modifiers: Vec::new(),
            },
        ])?,
    });
    let device_bytes = payload(&[
        &[0, 0, 1, 0xac, 0x02, 2, 0, 0, 2, 0],
        &[0x81, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01],
        &[1, 1, 0],
    ]);
    let still_request = GuestMessage::RequestSurface(SurfaceRequest {
        surface: SurfaceId(7),
        size: SurfaceSize {
            width: non_zero(512),
            height: non_zero(384),
        },
        pixels: SurfacePixels::Rgb {
            format: RgbFormat::RgbaF16,
            alpha: SurfaceAlpha::Premultiplied,
        },
        primaries: Primaries::Rec2020,
        transfer: Transfer::Linear,
        access: SurfaceAccess::Gpu,
        buffers: NonZeroU8::MIN.saturating_add(2),
        refresh: RefreshConfig::Fixed(FixedRate::Interval(sixty_hertz()?)),
    });
    let still_request_bytes = payload(&[
        &[0, 1, 7, 0x80, 0x04, 0x80, 0x03, 0, 2, 1, 2, 1, 1, 3, 1, 1],
        &SIXTY_HERTZ_BYTES,
    ]);
    let video_request = GuestMessage::RequestSurface(SurfaceRequest {
        surface: SurfaceId(9),
        size: SurfaceSize {
            width: non_zero(1920),
            height: non_zero(1080),
        },
        pixels: SurfacePixels::Ycbcr {
            format: YcbcrFormat::Nv12,
            encoding: YcbcrEncoding {
                model: YcbcrModel::Bt709,
                range: YcbcrRange::Narrow,
            },
        },
        primaries: Primaries::Srgb,
        transfer: Transfer::Srgb,
        access: SurfaceAccess::Cpu,
        buffers: NonZeroU8::MIN,
        refresh: RefreshConfig::Variable,
    });
    let recolor = |encoding| {
        GuestMessage::RecolorSurface(RecolorSurface {
            surface: SurfaceId(7),
            color: SurfaceColor {
                primaries: Primaries::DisplayP3,
                transfer: Transfer::Pq,
                encoding,
            },
        })
    };
    let recolor_alpha = recolor(ColorEncoding::Rgb(SurfaceAlpha::Straight));
    let recolor_ycbcr = recolor(ColorEncoding::Ycbcr(YcbcrEncoding {
        model: YcbcrModel::Bt2020,
        range: YcbcrRange::Full,
    }));
    let cases = [
        (device, 22, device_bytes),
        (still_request, 21, still_request_bytes),
        (
            video_request,
            16,
            vec![0, 1, 9, 0x80, 0x0f, 0xb8, 0x08, 1, 0, 1, 1, 0, 0, 0, 1, 0],
        ),
        (recolor_alpha, 7, vec![0, 4, 7, 1, 2, 0, 2]),
        (recolor_ycbcr, 8, vec![0, 4, 7, 1, 2, 1, 2, 0]),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            guest_bytes(agreed, message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}

#[test]
fn host_surface_answers_and_releases_of_the_first_version_keep_their_bytes() -> Result<(), TestError>
{
    let agreed = agree_in_memory()?;
    let plane = |offset| PlaneLayout {
        offset,
        row_stride: non_zero(2048),
    };
    let buffers = HostMessage::Surface(SurfaceAnswer {
        surface: SurfaceId(7),
        outcome: SurfaceOutcome::Handed(HandedSurface::Buffers {
            modifier: FormatModifier(0),
            buffers: NonEmptyList::try_new(vec![HandedBuffer {
                memory: AttachmentIndex(0),
                planes: NonEmptyList::try_new(vec![plane(0), plane(786_432)])?,
            }])?,
        }),
    });
    let buffers_bytes = vec![
        4, 7, 0, 0, 0, 1, 0, 2, 0, 0x80, 0x10, 0x80, 0x80, 0x30, 0x80, 0x10,
    ];
    let queue = HostMessage::Surface(SurfaceAnswer {
        surface: SurfaceId(9),
        outcome: SurfaceOutcome::Handed(HandedSurface::Queue),
    });
    let refused = |refusal| {
        HostMessage::Surface(SurfaceAnswer {
            surface: SurfaceId(8),
            outcome: SurfaceOutcome::Refused(refusal),
        })
    };
    let released = |after| {
        HostMessage::Released(Released {
            surface: SurfaceId(7),
            buffer: 1,
            after,
        })
    };
    let cases = [
        (buffers, 16, buffers_bytes),
        (queue, 4, vec![4, 9, 0, 1]),
        (
            refused(SurfaceRefusal::UnsupportedFormat),
            4,
            vec![4, 8, 1, 0],
        ),
        (
            refused(SurfaceRefusal::LargerThanDevice),
            4,
            vec![4, 8, 1, 1],
        ),
        (
            refused(SurfaceRefusal::OutOfDeviceMemory),
            4,
            vec![4, 8, 1, 2],
        ),
        (refused(SurfaceRefusal::Unavailable), 4, vec![4, 8, 1, 3]),
        (released(Some(AttachmentIndex(0))), 5, vec![5, 7, 1, 1, 0]),
        (released(None), 4, vec![5, 7, 1, 0]),
        (HostMessage::SurfaceLost(SurfaceId(7)), 2, vec![10, 7]),
    ];
    for (message, length, payload) in cases {
        assert_eq!(
            host_bytes(agreed, &message)?,
            frame(&[HEAD, length], &payload)
        );
    }
    Ok(())
}
