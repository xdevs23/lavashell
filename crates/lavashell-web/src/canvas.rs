// SPDX-License-Identifier: GPL-3.0-only
use send_wrapper::SendWrapper;
use web_sys::HtmlCanvasElement;

#[derive(Clone)]
pub struct WebCanvas(SendWrapper<HtmlCanvasElement>);

impl WebCanvas {
    #[must_use]
    pub fn new(element: HtmlCanvasElement) -> Self {
        Self(SendWrapper::new(element))
    }

    #[must_use]
    pub fn element(&self) -> &HtmlCanvasElement {
        &self.0
    }
}
