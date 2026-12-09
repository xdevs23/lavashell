// SPDX-License-Identifier: GPL-3.0-only
#![cfg(target_arch = "wasm32")]
#![forbid(unsafe_code)]

mod animation_frames;
mod aria;
mod canvas;
mod canvas_layout;
mod clock;
mod dom_input;
mod error;
mod event_loop;
mod js_exception;
mod listeners;
mod logging;
mod media_query;
mod mirrors;
mod overlay;
mod page;
mod platform;
mod preferences;
mod renderer;
mod shortcut;
mod text_input;

pub use canvas::WebCanvas;
pub use error::{OverlayKind, OverlayTag, WebPlatformError};
pub use event_loop::BrowserEventLoop;
pub use js_exception::JsException;
pub use listeners::DomEvent;
pub use logging::{install_console_logger, install_panic_hook};
pub use mirrors::{DomMirror, DomMirrorStart, StartedMirror, WebExtensions};
pub use page::WebPage;
pub use platform::{WebControl, WebControlError, WebPlatform, WebSetup};
pub use renderer::{
    RegisteredWebBackend, RegisteredWebRenderer, WebDisplay, WebPreparation, WebPreparer,
    prepare_display, register_web_preparer,
};
