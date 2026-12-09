// SPDX-License-Identifier: GPL-3.0-only
use crate::js_exception::JsException;
use crate::listeners::DomEvent;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use lavashell_renderer::RendererFailure;
use lavashell_store::SelectionError;
use lavashell_web_host::WebHostError;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKind {
    TextInput,
    Accessibility,
}

impl OverlayKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TextInput => "text input",
            Self::Accessibility => "accessibility",
        }
    }
}

impl fmt::Display for OverlayKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayTag {
    Div,
    Textarea,
    Input,
}

impl OverlayTag {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Div => "div",
            Self::Textarea => "textarea",
            Self::Input => "input",
        }
    }
}

impl fmt::Display for OverlayTag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WebPlatformError {
    #[error("no graphics renderer could start for the web canvas")]
    PrepareRenderer(#[source] SelectionError<RendererFailure>),
    #[error("the browser page has no global window")]
    NoWindow,
    #[error("the browser window has no document")]
    NoDocument,
    #[error("the browser window has no performance clock")]
    NoPerformance,
    #[error("cannot read the browser platform string")]
    ReadPlatform(#[source] JsException),
    #[error("cannot read the computed style of the canvas")]
    ReadComputedStyle(#[source] JsException),
    #[error("the browser returned no computed style for the canvas")]
    NoComputedStyle,
    #[error("the computed style of the canvas reports no line height or font size in CSS pixels")]
    NoLineHeight,
    #[error("cannot configure the canvas for input")]
    ConfigureCanvas(#[source] JsException),
    #[error("cannot create the hidden {overlay} element")]
    CreateOverlayElement {
        overlay: OverlayKind,
        #[source]
        cause: JsException,
    },
    #[error("created <{actual}> instead of <{expected}> for the {overlay} overlay")]
    UnexpectedOverlayElement {
        overlay: OverlayKind,
        expected: OverlayTag,
        actual: String,
    },
    #[error("the browser document has no body or root element to host the {0} overlay")]
    NoOverlayHost(OverlayKind),
    #[error("cannot configure the hidden {overlay} element")]
    ConfigureOverlayElement {
        overlay: OverlayKind,
        #[source]
        cause: JsException,
    },
    #[error("cannot attach the hidden {overlay} element to the document")]
    AttachOverlayElement {
        overlay: OverlayKind,
        #[source]
        cause: JsException,
    },
    #[error("cannot match the media query {query}")]
    MatchMedia {
        query: String,
        #[source]
        cause: JsException,
    },
    #[error("the browser returned no media query list for {query}")]
    NoMediaQueryList { query: String },
    #[error("cannot attach the {event} listener")]
    Listen {
        event: DomEvent,
        #[source]
        cause: JsException,
    },
    #[error("cannot create the resize observer for the canvas")]
    CreateResizeObserver(#[source] JsException),
    #[error("the browser platform only runs on an event loop")]
    RequiresEventLoop,
    #[error("the browser event loop stopped before the run reported an outcome")]
    EventLoopDropped,
    #[error("the web host refused a platform request or event")]
    Host(#[from] WebHostError),
    #[error("cannot request an animation frame from the browser")]
    RequestAnimationFrame(#[source] JsException),
    #[error("cannot set the CSS cursor on the canvas")]
    SetCursor(#[source] JsException),
    #[error("cannot capture pointer {pointer_id} on the canvas")]
    CapturePointer {
        pointer_id: i32,
        #[source]
        cause: JsException,
    },
}

impl NamesNextStep for WebPlatformError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::PrepareRenderer(error) => error.next_step(),
            Self::NoWindow
            | Self::NoDocument
            | Self::NoPerformance
            | Self::ReadPlatform(_)
            | Self::ReadComputedStyle(_)
            | Self::NoComputedStyle
            | Self::NoLineHeight
            | Self::ConfigureCanvas(_)
            | Self::CreateOverlayElement { .. }
            | Self::UnexpectedOverlayElement { .. }
            | Self::NoOverlayHost(_)
            | Self::ConfigureOverlayElement { .. }
            | Self::AttachOverlayElement { .. }
            | Self::MatchMedia { .. }
            | Self::NoMediaQueryList { .. }
            | Self::Listen { .. }
            | Self::CreateResizeObserver(_)
            | Self::RequiresEventLoop
            | Self::EventLoopDropped
            | Self::Host(_)
            | Self::RequestAnimationFrame(_)
            | Self::SetCursor(_)
            | Self::CapturePointer { .. } => NextStep::ReportTheFailure,
        }
    }
}
