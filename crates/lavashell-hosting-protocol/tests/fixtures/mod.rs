// SPDX-License-Identifier: GPL-3.0-only

use lavashell_core::geometry::{Insets, NonNegativeInsets, NonNegativeSize, Point, Size};
use lavashell_core::platform::{ColorScheme, LayoutDirection, ScrollPhysics};
use lavashell_core::preferences::{ContrastPreference, MotionPreference, TextScaling};
use lavashell_core::units::{Density, Dp, NumberError};
use lavashell_core::view::InputEvent;
use lavashell_hosting_protocol::{
    AttachmentIndex, FixedRate, ForwardedInput, GuestList, GuestMessage, GuestViewport, HostFacts,
    HostMessage, InputSequence, ListPull, Present, PresentTiming, Primaries, RefreshConfig,
    RgbFormat, SurfaceAccess, SurfaceAlpha, SurfaceId, SurfacePixels, SurfaceRequest, SurfaceSize,
    Transfer,
};
use std::num::{NonZeroU8, NonZeroU32};

pub fn viewport_of_width(width: f64) -> Result<HostMessage, NumberError> {
    Ok(HostMessage::Viewport(GuestViewport {
        size: NonNegativeSize::try_new(Size::new(Dp::new(width), Dp::new(240.0)))?,
        density: Density::ONE,
        insets: NonNegativeInsets::try_new(Insets {
            top: Dp::new(24.0),
            ..Insets::default()
        })?,
    }))
}

pub fn facts_in(color_scheme: ColorScheme) -> HostMessage {
    HostMessage::Facts(HostFacts {
        color_scheme,
        motion: MotionPreference::Reduced,
        text_scaling: TextScaling::default(),
        layout_direction: LayoutDirection::RightToLeft,
        scroll_physics: ScrollPhysics::AOSP_DEFAULT,
        contrast: ContrastPreference::NoPreference,
        reduced_transparency: false,
    })
}

pub fn pointer_move(sequence: u64, x: f64) -> HostMessage {
    HostMessage::Input(ForwardedInput {
        sequence: InputSequence(sequence),
        event: InputEvent::Move(Point::new(Dp::new(x), Dp::new(12.0))),
    })
}

pub fn request_surface(surface: u64) -> GuestMessage {
    GuestMessage::RequestSurface(SurfaceRequest {
        surface: SurfaceId(surface),
        size: SurfaceSize {
            width: NonZeroU32::MIN.saturating_add(511),
            height: NonZeroU32::MIN.saturating_add(383),
        },
        pixels: SurfacePixels::Rgb {
            format: RgbFormat::Rgba8,
            alpha: SurfaceAlpha::Premultiplied,
        },
        primaries: Primaries::Srgb,
        transfer: Transfer::Srgb,
        access: SurfaceAccess::Gpu,
        buffers: NonZeroU8::MIN.saturating_add(1),
        refresh: RefreshConfig::Fixed(FixedRate::Display),
    })
}

pub fn present_now(surface: u64, ready: Option<u64>) -> GuestMessage {
    GuestMessage::Present(Present {
        surface: SurfaceId(surface),
        buffer: 1,
        ready: ready.map(AttachmentIndex),
        timing: PresentTiming::Now,
    })
}

pub fn pull(list: GuestList, count: u32) -> HostMessage {
    HostMessage::Pull(ListPull { list, count })
}
