// SPDX-License-Identifier: GPL-3.0-only

use crate::{
    BUFFERS, FIXED, FRAME_DUE, GPU, HANDED, INTERVAL, MESSAGE, NANOSECONDS_PER_SECOND, NOT_FINITE,
    REQUEST_SURFACE, SCENE_TARGET, SET_REFRESH, SHOW_SURFACE, SURFACE_ANSWER, TestError, VARIABLE,
    assert_fails_to_decode, guest_failure, head, host_failure, not_finite, refused, scene_failure,
    scene_frames,
};
use lavashell_core::geometry::PixelSize;
use lavashell_core::scene::tree::SceneNodeId;
use lavashell_hosting_protocol::{
    AttachmentIndex, FieldsDecodeError, FormatModifier, MessageReadError, Primaries, RgbFormat,
    SurfaceAlpha, SurfaceFormat, SurfaceId, SurfacePixels, Transfer, WireRefusal, YcbcrFormat,
};

const DEVICE: u8 = 0;
const RGB_PIXELS: u8 = 0;
const YCBCR_PIXELS: u8 = 1;

const PREMULTIPLIED_RGBA8: SurfacePixels = SurfacePixels::Rgb {
    format: RgbFormat::Rgba8,
    alpha: SurfaceAlpha::Premultiplied,
};

const REFUSED_BY_A_LIST_RULE: MessageReadError =
    MessageReadError::Fields(FieldsDecodeError::Decode(postcard::Error::SerdeDeCustom));

#[test]
fn a_surface_placed_at_an_origin_that_is_not_finite_fails_to_decode() -> Result<(), TestError> {
    for number in NOT_FINITE {
        for origin in [[number, 0.0], [0.0, number]] {
            let element = (SHOW_SURFACE, SceneNodeId(3), SurfaceId(7), origin);
            let stream = scene_frames(&element)?;
            assert_eq!(guest_failure(&stream)?, Some(refused(not_finite(number))));
        }
    }
    let outside_the_box = (
        SHOW_SURFACE,
        SceneNodeId(3),
        SurfaceId(7),
        [-1.0e9, f64::MAX],
    );
    assert_eq!(scene_failure(&scene_frames(&outside_the_box)?)?, None);
    Ok(())
}

fn surface_request_of(
    size: PixelSize,
    pixels: &impl serde::Serialize,
    buffers: u8,
) -> Result<Vec<u8>, postcard::Error> {
    head(&(
        MESSAGE,
        REQUEST_SURFACE,
        SurfaceId(7),
        size,
        pixels,
        Primaries::Srgb,
        Transfer::Srgb,
        GPU,
        buffers,
        VARIABLE,
    ))
}

fn surface_request(size: PixelSize, buffers: u8) -> Result<Vec<u8>, postcard::Error> {
    surface_request_of(size, &PREMULTIPLIED_RGBA8, buffers)
}

#[test]
fn a_surface_request_without_pixels_or_buffers_fails_to_decode() -> Result<(), TestError> {
    for size in [
        PixelSize::new(0, 0),
        PixelSize::new(0, 64),
        PixelSize::new(64, 0),
    ] {
        let stream = surface_request(size, 1)?;
        assert_fails_to_decode(guest_failure(&stream)?.as_ref(), &format!("{size:?}"));
    }
    let without_buffers = surface_request(PixelSize::new(1, 1), 0)?;
    assert_fails_to_decode(guest_failure(&without_buffers)?.as_ref(), "no buffers");
    let drawable = surface_request(PixelSize::new(1, 1), 1)?;
    assert_eq!(guest_failure(&drawable)?, None);
    Ok(())
}

#[test]
fn a_surface_request_that_pairs_a_format_with_the_encoding_of_the_other_family_fails_to_decode()
-> Result<(), TestError> {
    let one_pixel = PixelSize::new(1, 1);
    let rgb_with_a_ycbcr_format = (RGB_PIXELS, 3_u8, SurfaceAlpha::Opaque);
    assert_eq!(
        guest_failure(&surface_request_of(one_pixel, &rgb_with_a_ycbcr_format, 1)?)?,
        Some(refused(WireRefusal::UnknownTag {
            enum_name: "RgbFormat",
            tag: 3,
        }))
    );
    let ycbcr_with_an_rgb_format = (YCBCR_PIXELS, 2_u8, 1_u8, 1_u8);
    assert_eq!(
        guest_failure(&surface_request_of(
            one_pixel,
            &ycbcr_with_an_rgb_format,
            1
        )?)?,
        Some(refused(WireRefusal::UnknownTag {
            enum_name: "YcbcrFormat",
            tag: 2,
        }))
    );
    Ok(())
}

type WireBuffer = (AttachmentIndex, Vec<(u64, u32)>);

fn buffers_of_one_plane(count: u64) -> Vec<WireBuffer> {
    (0..count)
        .map(|memory| (AttachmentIndex(memory), vec![(0, 256)]))
        .collect()
}

fn handed_buffers(buffers: Vec<WireBuffer>) -> Result<Vec<u8>, postcard::Error> {
    head(&(
        SURFACE_ANSWER,
        SurfaceId(7),
        HANDED,
        BUFFERS,
        FormatModifier(0),
        buffers,
    ))
}

#[test]
fn a_surface_handed_out_without_buffers_or_a_buffer_without_planes_or_stride_fails_to_decode()
-> Result<(), TestError> {
    let failing = [
        ("no buffers", Vec::new()),
        ("no planes", vec![(AttachmentIndex(0), Vec::new())]),
        ("a zero stride", vec![(AttachmentIndex(0), vec![(0, 0)])]),
        (
            "a later buffer without planes",
            vec![
                (AttachmentIndex(0), vec![(0, 256)]),
                (AttachmentIndex(1), Vec::new()),
            ],
        ),
    ];
    for (what, buffers) in failing {
        let stream = handed_buffers(buffers)?;
        assert_fails_to_decode(host_failure(&stream)?.as_ref(), what);
    }
    let two_planes = handed_buffers(vec![(AttachmentIndex(0), vec![(0, 256), (4096, 256)])])?;
    assert_eq!(host_failure(&two_planes)?, None);
    Ok(())
}

#[test]
fn a_surface_handed_out_with_more_buffers_than_a_buffer_index_addresses_fails_to_decode()
-> Result<(), TestError> {
    let most = handed_buffers(buffers_of_one_plane(255))?;
    assert_eq!(host_failure(&most)?, None);
    let one_more = handed_buffers(buffers_of_one_plane(256))?;
    assert_eq!(host_failure(&one_more)?, Some(REFUSED_BY_A_LIST_RULE));
    Ok(())
}

#[test]
fn a_buffer_with_more_planes_than_a_framebuffer_holds_fails_to_decode() -> Result<(), TestError> {
    let planes =
        |count: u64| -> Vec<(u64, u32)> { (0..count).map(|plane| (plane * 4096, 256)).collect() };
    let four = handed_buffers(vec![(AttachmentIndex(0), planes(4))])?;
    assert_eq!(host_failure(&four)?, None);
    let five = handed_buffers(vec![(AttachmentIndex(0), planes(5))])?;
    assert_eq!(host_failure(&five)?, Some(REFUSED_BY_A_LIST_RULE));
    Ok(())
}

fn device(formats: &[SurfaceFormat]) -> Result<Vec<u8>, postcard::Error> {
    let supported: Vec<_> = (formats.iter())
        .map(|format| (*format, vec![FormatModifier(0)]))
        .collect();
    head(&(MESSAGE, DEVICE, Some(128_u64), supported))
}

#[test]
fn a_device_that_lists_a_format_twice_fails_to_decode() -> Result<(), TestError> {
    let rgba8 = SurfaceFormat::Rgb(RgbFormat::Rgba8);
    let nv12 = SurfaceFormat::Ycbcr(YcbcrFormat::Nv12);
    for formats in [vec![rgba8, rgba8], vec![nv12, rgba8, nv12]] {
        assert_eq!(
            guest_failure(&device(&formats)?)?,
            Some(REFUSED_BY_A_LIST_RULE),
            "{formats:?}"
        );
    }
    let p010 = SurfaceFormat::Ycbcr(YcbcrFormat::P010);
    for formats in [Vec::new(), vec![rgba8, nv12, p010]] {
        assert_eq!(guest_failure(&device(&formats)?)?, None, "{formats:?}");
    }
    Ok(())
}

fn frame_due(
    presentation: (u64, u32),
    refresh: Option<(u64, u32)>,
) -> Result<Vec<u8>, postcard::Error> {
    head(&(FRAME_DUE, SCENE_TARGET, presentation, refresh, 1_u64))
}

#[test]
fn a_duration_with_a_whole_second_of_nanoseconds_or_a_zero_refresh_fails_to_decode()
-> Result<(), TestError> {
    let failing = [
        ((0, NANOSECONDS_PER_SECOND), None),
        ((1, u32::MAX), None),
        ((1, 0), Some((0, NANOSECONDS_PER_SECOND))),
        ((1, 0), Some((0, 0))),
    ];
    for (presentation, refresh) in failing {
        let stream = frame_due(presentation, refresh)?;
        assert_fails_to_decode(
            host_failure(&stream)?.as_ref(),
            &format!("{presentation:?} {refresh:?}"),
        );
    }
    for (presentation, refresh) in [
        ((0, 0), None),
        ((u64::MAX, NANOSECONDS_PER_SECOND - 1), Some((0, 1))),
    ] {
        assert_eq!(host_failure(&frame_due(presentation, refresh)?)?, None);
    }
    Ok(())
}

#[test]
fn a_fixed_refresh_interval_of_zero_fails_to_decode() -> Result<(), TestError> {
    let interval = |seconds: u64, nanoseconds: u32| {
        head(&(
            MESSAGE,
            SET_REFRESH,
            SCENE_TARGET,
            FIXED,
            INTERVAL,
            (seconds, nanoseconds),
        ))
    };
    assert_fails_to_decode(guest_failure(&interval(0, 0)?)?.as_ref(), "a zero interval");
    assert_eq!(guest_failure(&interval(0, 1)?)?, None);
    Ok(())
}
