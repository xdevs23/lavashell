// SPDX-License-Identifier: GPL-3.0-only

mod color;
mod device;
mod format;
mod handed;

use crate::{FrameSequence, MonotonicInstant, RefreshConfig};
use lavashell_core::geometry::PixelSize;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};
use std::num::{NonZeroU8, NonZeroU32};

pub use color::{
    ColorEncoding, Primaries, SurfaceAlpha, SurfaceColor, Transfer, YcbcrEncoding, YcbcrModel,
    YcbcrRange,
};
pub use device::{FormatListedTwice, GuestDevice, SupportedFormat, SupportedFormats};
pub use format::{RgbFormat, SurfaceFormat, SurfacePixels, YcbcrFormat};
pub use handed::{
    FormatModifier, HandedBuffer, HandedSurface, MOST_BUFFER_PLANES, MOST_HANDED_BUFFERS,
    PlaneLayout, SurfaceAnswer, SurfaceOutcome, SurfaceRefusal,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SurfaceId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AttachmentIndex(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceSize {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

impl SurfaceSize {
    #[must_use]
    pub const fn pixel_size(self) -> PixelSize {
        PixelSize::new(self.width.get(), self.height.get())
    }
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum SurfaceAccess {
        Cpu,
        Gpu,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceRequest {
    pub surface: SurfaceId,
    pub size: SurfaceSize,
    pub pixels: SurfacePixels,
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub access: SurfaceAccess,
    pub buffers: NonZeroU8,
    pub refresh: RefreshConfig,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecolorSurface {
    pub surface: SurfaceId,
    pub color: SurfaceColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresentTiming {
    Due(FrameSequence),
    At(MonotonicInstant),
    Now,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Present {
    pub surface: SurfaceId,
    pub buffer: u8,
    pub ready: Option<AttachmentIndex>,
    pub timing: PresentTiming,
}

impl Present {
    pub(crate) const MOST_ATTACHMENTS: usize = 1;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    pub surface: SurfaceId,
    pub buffer: u8,
    pub after: Option<AttachmentIndex>,
}

impl Released {
    pub(crate) const MOST_ATTACHMENTS: usize = 1;
}
