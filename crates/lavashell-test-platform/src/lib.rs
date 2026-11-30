// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod capture;
mod clock;
mod error;
mod frame_interval;
mod host_input;
mod host_renderer;
mod linux_key_code;
mod no_backend;
mod pace;
mod platform;
mod record_requests;
mod recording;
mod registered;
mod rest;
mod screen;
mod script;
mod session;
#[cfg(test)]
mod tests;
mod windows;

pub use capture::FrameCapture;
pub use error::Error;
pub use frame_interval::{FrameInterval, FrameRateError};
pub use host_input::HostInput;
pub use host_renderer::{HostBackend, HostRenderer, HostRendererError, HostStartError};
pub use no_backend::NoBackend;
pub use pace::{LatestPace, Pace, PacedLinks};
pub use platform::{ScriptedHost, TestPlatform};
pub use record_requests::RecordRequests;
pub use recording::{RecordedFrame, RecordedFrames, RenderCpuTime};
pub use registered::system_fonts;
pub use rest::is_at_rest;
pub use script::HostScript;
