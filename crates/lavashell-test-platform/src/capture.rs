// SPDX-License-Identifier: GPL-3.0-only
use crate::{Error, RecordedFrame, RenderCpuTime};
use lavashell_actor::{Merge, MergeEffect, Sender};
use lavashell_core::frame::FrameTime;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{FrameOutcome, PresentFrame, SurfaceControl};
use lavashell_renderer::Pixels;
use lavashell_renderer::skia::Canvas;
use lavashell_runtime::CpuStamp;
use std::cell::OnceCell;
use std::time::Duration;

pub struct FrameCapture {
    surface: SurfaceId,
    mode: CaptureMode,
    shown: Sender<ShownFrame>,
    painted: Option<PaintedFrame>,
    presented: Option<PaintedFrame>,
}

struct PaintedFrame {
    time: FrameTime,
    pixels: Option<Pixels>,
    readback_cpu: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMode {
    WithoutPixels,
    WithPixels,
}

pub(crate) struct ShownFrame {
    pub(crate) surface: SurfaceId,
    pub(crate) time: FrameTime,
    pub(crate) pixels: Option<Pixels>,
    pub(crate) png: OnceCell<Vec<u8>>,
    pub(crate) render_cpu: Option<Duration>,
    pub(crate) readback_cpu: Duration,
}

impl FrameCapture {
    pub(crate) fn new(surface: SurfaceId, mode: CaptureMode, shown: Sender<ShownFrame>) -> Self {
        Self {
            surface,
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
        let png = if let Some(png) = self.png.get() {
            png
        } else {
            let encoded =
                (pixels.png()).map_err(|source| Error::EncodeFrame { surface, source })?;
            self.png.get_or_init(|| encoded)
        };
        Ok(Some(RecordedFrame {
            surface,
            time: self.time,
            png: png.clone(),
            render_cpu: RenderCpuTime {
                total: (self.render_cpu).ok_or(Error::ReadRenderCpuClock { surface })?,
                readback: self.readback_cpu,
            },
        }))
    }
}

impl CaptureMode {
    fn read_pixels_if_wanted(
        self,
        canvas: &Canvas,
    ) -> Result<Option<Pixels>, lavashell_renderer::Error> {
        match self {
            Self::WithoutPixels => Ok(None),
            Self::WithPixels => Pixels::read(canvas).map(Some),
        }
    }
}

impl SurfaceControl for FrameCapture {
    type Error = Error;
    type Message = CaptureMode;

    fn receive(&mut self, mode: CaptureMode) {
        self.mode = mode;
    }

    fn painted(&mut self, frame: &PresentFrame, canvas: &Canvas) -> Result<(), Error> {
        let surface = self.surface;
        let readback = CpuStamp::now();
        let pixels = (self.mode.read_pixels_if_wanted(canvas))
            .map_err(|source| Error::ReadFrame { surface, source })?;
        let readback_cpu = (readback.and_then(CpuStamp::elapsed))
            .ok_or(Error::ReadReadbackCpuClock { surface })?;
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

    fn measured(&mut self, render_cpu: Option<Duration>) {
        if let Some(frame) = self.presented.take() {
            let _script_gone_after_the_run = self.shown.push(ShownFrame {
                surface: self.surface,
                time: frame.time,
                pixels: frame.pixels,
                png: OnceCell::new(),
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
