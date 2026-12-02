// SPDX-License-Identifier: GPL-3.0-only

mod accessibility;
mod backend;
mod capability;
mod clipboard;
mod control;
mod drag;
mod event;
mod focus_grab;
mod input;
mod native_window;
mod output;
mod panel;
mod pipeline_cache_file;
mod pipeline_cache_writer;
mod platform;
mod registered_backend;
mod registered_display;
mod request;
mod session_lock;
mod streams;
mod surface;
mod surface_renderer;
#[cfg(test)]
mod test_merge;
mod text_input;
mod timing;
mod watch;
mod window_control;

pub use accessibility::{AccessibilityEvent, AccessibilityRequest, tree_difference};
#[cfg(any(test, feature = "test-support"))]
pub use backend::NoBackend;
pub use backend::{Backend, HeadlessRendererBackend, PainterSetup, RendererBackend, RendererSetup};
pub use capability::Capability;
pub use clipboard::{
    ClipboardEvent, ClipboardRequest, FormatId, ReceiveId, ReceiveRefusal, SelectionId,
    SelectionRefusal,
};
#[cfg(any(test, feature = "test-support"))]
pub use control::NoControl;
pub use control::{CommitOutcome, FrameOutcome, PresentFrame, SurfaceControl};
pub use drag::{
    DragDevice, DragReceiveRefusal, DragRefusal, DragSourceEvent, DragSourceId, DragSourceRequest,
    DragTargetEvent, DragTargetRequest,
};
pub use event::PlatformEvent;
pub use focus_grab::{FocusGrabEvent, FocusGrabRequest};
pub use input::{
    DeviceEvent, InputPress, InputRequest, InputSerial, KeyAction, KeyPress, KeyboardDevice,
    MovingTouch, PointerDevice, PointerPress, PressState, TouchFrame, TouchMotion,
};
pub use lavashell_renderer::SurfaceContents;
pub use native_window::NativeDisplay;
pub use output::{OutputEvent, OutputId};
pub use panel::{KeyboardMode, PanelRequest};
pub use pipeline_cache_file::{PipelineCacheFile, PipelineCacheFileDefect, PipelineCacheFileError};
pub use pipeline_cache_writer::{PipelineCacheWriter, PipelineCacheWriterStopped};
pub use platform::{
    Connection, HostFacts, Platform, PlatformLinks, RenderedPlatform, Reports, SurfaceAttachment,
};
pub use registered_backend::{AnyControl, RegisteredBackend, RegisteredRenderer};
pub use registered_display::{
    RegisteredDisplay, RegisteredDisplayError, RegistrableDisplay, add_display,
};
pub use request::PlatformRequest;
pub use session_lock::{SessionLockEvent, SessionLockRequest};
pub use streams::StreamTask;
pub use surface::{
    Attach, CreateRefusal, PanelRole, Role, SurfaceAlpha, SurfaceAppearance, SurfaceEvent,
    SurfaceRequest, SurfaceSpec, WindowPlacement, WindowRole,
};
pub use surface_renderer::{Drawn, Reattach, SurfaceRenderer};
pub use text_input::TextInputRequest;
pub use timing::TimingEvent;
pub use watch::{Readiness, WatchEvent, WatchId, WatchRequest};
pub use window_control::WindowControlRequest;
