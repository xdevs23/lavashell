// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, RecordedFrame, RenderCpuTime};
use lavashell_actor::{Merge, MergeEffect, Sender};
use lavashell_core::frame::{FrameTime, ThreadCpuClockError, ThreadCpuStamp};
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{OutputColorSpace, ReadbackPixels, ReadbackRequest, WorkingImage};
use lavashell_draw_image::encode_png;
use lavashell_platform::{FrameOutcome, PresentFrame, SurfaceControl};
use std::sync::Arc;
use std::time::Duration;

pub struct FrameCapture {
    surface: SurfaceId,
    color_space: OutputColorSpace,
    mode: CaptureMode,
    shown: Sender<ShownFrame>,
    painted: Option<PaintedFrame>,
    presented: Option<PaintedFrame>,
}

struct PaintedFrame {
    time: FrameTime,
    pixels: Option<Arc<WorkingImage>>,
    readback_cpu: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    WithoutPixels,
    WithPixels,
}

pub(crate) struct ShownFrame {
    pub(crate) surface: SurfaceId,
    pub(crate) color_space: OutputColorSpace,
    pub(crate) time: FrameTime,
    pub(crate) pixels: Option<Arc<WorkingImage>>,
    pub(crate) render_cpu: Result<Duration, ThreadCpuClockError>,
    pub(crate) readback_cpu: Duration,
}

impl FrameCapture {
    pub(crate) fn new(
        surface: SurfaceId,
        color_space: OutputColorSpace,
        mode: CaptureMode,
        shown: Sender<ShownFrame>,
    ) -> Self {
        Self {
            surface,
            color_space,
            mode,
            shown,
            painted: None,
            presented: None,
        }
    }
}

impl ShownFrame {
    pub(crate) fn recorded(&self) -> Result<Option<RecordedFrame>, Error> {
        let Some(pixels) = &self.pixels else {
            return Ok(None);
        };
        let surface = self.surface;
        let png = encode_png(pixels, self.color_space)
            .map_err(|source| Error::EncodeFrame { surface, source })?;
        Ok(Some(RecordedFrame {
            surface,
            time: self.time,
            png,
            color_space: self.color_space,
            render_cpu: RenderCpuTime {
                total: (self.render_cpu)
                    .map_err(|source| Error::ReadRenderCpuClock { surface, source })?,
                readback: self.readback_cpu,
            },
        }))
    }
}

impl CaptureMode {
    const fn readback(self) -> ReadbackRequest {
        match self {
            Self::WithoutPixels => ReadbackRequest::None,
            Self::WithPixels => ReadbackRequest::WorkingPixels,
        }
    }
}

impl SurfaceControl for FrameCapture {
    type Error = Error;
    type Message = CaptureMode;

    fn receive(&mut self, mode: CaptureMode) {
        self.mode = mode;
    }

    fn readback(&self) -> ReadbackRequest {
        self.mode.readback()
    }

    fn painted(&mut self, frame: &PresentFrame, pixels: &ReadbackPixels) -> Result<(), Error> {
        let surface = self.surface;
        let readback = ThreadCpuStamp::now();
        let pixels = pixels.working().cloned().map(Arc::new);
        let readback_cpu = (readback.and_then(ThreadCpuStamp::elapsed))
            .map_err(|source| Error::ReadReadbackCpuClock { surface, source })?;
        self.painted = Some(PaintedFrame {
            time: frame.time,
            pixels,
            readback_cpu,
        });
        Ok(())
    }

    fn after_present(&mut self, outcome: FrameOutcome) {
        self.presented = (self.painted.take()).filter(|_| outcome == FrameOutcome::Shown);
    }

    fn measured(&mut self, render_cpu: Result<Duration, ThreadCpuClockError>) {
        if let Some(frame) = self.presented.take() {
            let _script_gone_after_the_run = self.shown.push(ShownFrame {
                surface: self.surface,
                color_space: self.color_space,
                time: frame.time,
                pixels: frame.pixels,
                render_cpu,
                readback_cpu: frame.readback_cpu,
            });
        }
    }
}

impl Merge for ShownFrame {
    type Key = ();

    fn effect(&self) -> MergeEffect<()> {
        MergeEffect::Appends
    }
}
