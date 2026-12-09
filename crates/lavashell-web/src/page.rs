// SPDX-License-Identifier: GPL-3.0-only
use crate::canvas::WebCanvas;
use crate::error::WebPlatformError;
use web_sys::{Document, HtmlCanvasElement, Window};

#[derive(Clone)]
pub struct WebPage {
    window: Window,
    document: Document,
    canvas: WebCanvas,
}

impl WebPage {
    pub fn from_canvas(canvas: HtmlCanvasElement) -> Result<Self, WebPlatformError> {
        let window = web_sys::window().ok_or(WebPlatformError::NoWindow)?;
        let document = window.document().ok_or(WebPlatformError::NoDocument)?;
        Ok(Self {
            window,
            document,
            canvas: WebCanvas::new(canvas),
        })
    }

    #[must_use]
    pub fn window(&self) -> &Window {
        &self.window
    }

    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    #[must_use]
    pub fn canvas(&self) -> &WebCanvas {
        &self.canvas
    }
}
