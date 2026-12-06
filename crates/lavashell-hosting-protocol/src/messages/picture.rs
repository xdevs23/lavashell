// SPDX-License-Identifier: GPL-3.0-only

use lavashell_core::geometry::PixelSize;
use lavashell_core::image::PixelFormat;
use lavashell_enum_values::enum_with_values;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PictureId(pub u64);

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceRequest {
    pub picture: PictureId,
    pub size: SurfaceSize,
    pub format: PixelFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatModifier(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceLayout {
    pub offset: u64,
    pub row_stride: NonZeroU32,
    pub modifier: FormatModifier,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllocatedSurface {
    pub handle: AttachmentIndex,
    pub layout: SurfaceLayout,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceOutcome {
    Allocated(AllocatedSurface),
    Refused(SurfaceRefusal),
}

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum SurfaceRefusal {
        LargerThanBox,
        OutOfDeviceMemory,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceAnswer {
    pub picture: PictureId,
    pub outcome: SurfaceOutcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DrawnPicture {
    pub picture: PictureId,
    pub fence: Option<AttachmentIndex>,
}
