// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::frame::FrameTime;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{OutputColorSpace, WorkingImage};
use lavashell_draw_image::{EncodedImage, ImageFileError, LargestImage};
use lavashell_platform::{
    AccessibilityRequest, InputRequest, TextInputRequest, WindowControlRequest,
};
use std::collections::BTreeMap;
use std::time::Duration;

pub fn decode_frame_png(png: &[u8]) -> Result<WorkingImage, ImageFileError> {
    let encoded = EncodedImage::read(png)?;
    let size = encoded.size();
    let largest = LargestImage {
        side: size.width.max(size.height),
    };
    encoded.decode(size, largest)
}

pub struct RecordedFrames {
    frames: Vec<RecordedFrame>,
    app_ids: BTreeMap<SurfaceId, String>,
    window_requests: Vec<WindowControlRequest>,
    input_requests: Vec<InputRequest>,
    text_input_requests: Vec<TextInputRequest>,
    accessibility_requests: Vec<AccessibilityRequest>,
}

#[derive(Clone)]
pub struct RecordedFrame {
    pub surface: SurfaceId,
    pub time: FrameTime,
    pub png: Vec<u8>,
    pub color_space: OutputColorSpace,
    pub render_cpu: RenderCpuTime,
}

impl RecordedFrame {
    pub fn decode(&self) -> Result<WorkingImage, ImageFileError> {
        decode_frame_png(&self.png)
    }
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
        input_requests: Vec<InputRequest>,
        text_input_requests: Vec<TextInputRequest>,
        accessibility_requests: Vec<AccessibilityRequest>,
    ) -> Self {
        Self {
            frames,
            app_ids,
            window_requests,
            input_requests,
            text_input_requests,
            accessibility_requests,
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
    pub fn input_requests(&self) -> &[InputRequest] {
        &self.input_requests
    }

    #[must_use]
    pub fn text_input_requests(&self) -> &[TextInputRequest] {
        &self.text_input_requests
    }

    #[must_use]
    pub fn accessibility_requests(&self) -> &[AccessibilityRequest] {
        &self.accessibility_requests
    }

    #[must_use]
    pub fn into_frames(self) -> Vec<RecordedFrame> {
        self.frames
    }
}
