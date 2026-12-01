// SPDX-License-Identifier: GPL-3.0-only
use super::Painter;
use crate::failure::DrawFailure;
use lavashell_core::prelude::*;
use lavashell_draw::{ExternalColor, ExternalImageId, PixelRange};
use std::collections::HashMap;
use std::fmt;

#[derive(Default)]
pub struct StreamFrames {
    bound: HashMap<StreamId, BoundFrame>,
}

struct BoundFrame {
    image: BoundStreamImage,
    generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BoundStreamImage {
    pub(crate) image: ExternalImageId,
    pub(crate) crop: PixelRange,
    pub(crate) color: ExternalColor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum MissingStreamFrame {
    #[error("no frame is bound for the stream")]
    Unbound,
    #[error("the bound frame of the stream is another frame than the image shows")]
    Stale,
}

impl StreamFrames {
    pub fn bind(
        &mut self,
        image: &StreamImage,
        crop: PixelRange,
        color: ExternalColor,
    ) -> ExternalImageId {
        let external = (self.bound.get(&image.stream))
            .map_or_else(ExternalImageId::unique, |bound| bound.image.image.clone());
        let frame = BoundFrame {
            image: BoundStreamImage {
                image: external.clone(),
                crop,
                color,
            },
            generation: image.generation,
        };
        let _replaced_frame = self.bound.insert(image.stream.clone(), frame);
        external
    }

    pub(crate) fn image_of(
        &self,
        image: &StreamImage,
    ) -> Result<&BoundStreamImage, MissingStreamFrame> {
        let bound = (self.bound.get(&image.stream)).ok_or(MissingStreamFrame::Unbound)?;
        (bound.generation == image.generation)
            .then_some(&bound.image)
            .ok_or(MissingStreamFrame::Stale)
    }

    pub fn retire(&mut self, stream: &StreamId) {
        let _retired_frame = self.bound.remove(stream);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnsampledFormat {
    NeedsYcbcrConversion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StreamRejection {
    TooLarge,
    UnusableBuffer,
    BufferFormat(UnsampledFormat),
    CropOutside,
    ImportFailed,
}

impl fmt::Display for StreamRejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => {
                "a stream frame is larger than the maximum size set for the stream, so it is \
                 released without being drawn and the stream still shows the previous frame"
            }
            Self::UnusableBuffer => {
                "a stream frame has a buffer with several layers, a complete mipmap chain, \
                 protected content or without GPU sampled usage, or a buffer that the driver \
                 cannot describe, so it is released without being drawn and the stream still \
                 shows the previous frame"
            }
            Self::BufferFormat(UnsampledFormat::NeedsYcbcrConversion) => {
                "a stream frame has a buffer format that needs a YCbCr conversion, which the GPU \
                 does not support, so it is released without being drawn and the stream still \
                 shows the previous frame"
            }
            Self::CropOutside => {
                "a stream frame has a crop outside its buffer, so it is released without being \
                 drawn and the stream still shows the previous frame"
            }
            Self::ImportFailed => {
                "a stream frame failed to import into the GPU, so the renderer releases it \
                 without drawing it, and the stream draws nothing until the next frame"
            }
        })
    }
}

impl Painter {
    pub fn reject_stream_frame(&self, rejection: StreamRejection) {
        self.failures.record(DrawFailure::StreamRejected(rejection));
    }

    pub fn reject_stream_import(&self, cause: &(dyn std::error::Error + 'static)) {
        let failure = DrawFailure::StreamRejected(StreamRejection::ImportFailed);
        self.failures.record_caused(failure, cause);
    }
}

#[cfg(test)]
mod tests;
