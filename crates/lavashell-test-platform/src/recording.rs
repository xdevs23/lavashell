// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::FrameTime;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::OutputColorSpace;
use lavashell_platform::WindowControlRequest;
use std::collections::BTreeMap;
use std::time::Duration;

pub struct RecordedFrames {
    frames: Vec<RecordedFrame>,
    app_ids: BTreeMap<SurfaceId, String>,
    window_requests: Vec<WindowControlRequest>,
}

#[derive(Clone)]
pub struct RecordedFrame {
    pub surface: SurfaceId,
    pub time: FrameTime,
    pub png: Vec<u8>,
    pub color_space: OutputColorSpace,
    pub render_cpu: RenderCpuTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderCpuTime {
    pub total: Duration,
    pub readback: Duration,
}

impl RenderCpuTime {
    #[must_use]
    pub fn without_readback(self) -> Duration {
        self.total.saturating_sub(self.readback)
    }
}

impl RecordedFrames {
    pub(crate) fn new(
        frames: Vec<RecordedFrame>,
        app_ids: BTreeMap<SurfaceId, String>,
        window_requests: Vec<WindowControlRequest>,
    ) -> Self {
        Self {
            frames,
            app_ids,
            window_requests,
        }
    }

    #[must_use]
    pub fn frames(&self) -> &[RecordedFrame] {
        &self.frames
    }

    pub fn of_window<'a>(&'a self, app_id: &'a str) -> impl Iterator<Item = &'a RecordedFrame> {
        (self.frames.iter()).filter(move |frame| {
            self.app_ids
                .get(&frame.surface)
                .is_some_and(|id| id == app_id)
        })
    }

    #[must_use]
    pub fn window_requests(&self) -> &[WindowControlRequest] {
        &self.window_requests
    }

    #[must_use]
    pub fn into_frames(self) -> Vec<RecordedFrame> {
        self.frames
    }
}
