// SPDX-License-Identifier: GPL-3.0-only
use crate::aria::AriaMutation;
use crate::default_action::DefaultAction;
use crate::text_input::TextareaCommand;
use lavashell_core::geometry::PixelSize;
use lavashell_core::surface::SurfaceId;
use lavashell_platform::{PlatformEvent, SurfaceSpec, TimingEvent};

#[derive(Debug)]
pub enum HostOutput {
    View(PlatformEvent),
    Timing(TimingEvent),
    Browser(BrowserCommand),
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserCommand {
    ResizeCanvas(PixelSize),
    AttachSurface {
        surface: SurfaceId,
        spec: Box<SurfaceSpec>,
    },
    DetachSurface(SurfaceId),
    SetDocumentTitle(String),
    SetCursor(&'static str),
    RequestAnimationFrame,
    CapturePointer(i32),
    Textarea(TextareaCommand),
    Aria(AriaMutation),
}

#[derive(Debug)]
pub struct DomEventHandling {
    pub outputs: Vec<HostOutput>,
    pub default_action: DefaultAction,
}

impl DomEventHandling {
    pub(super) fn unhandled() -> Self {
        Self {
            outputs: Vec::new(),
            default_action: DefaultAction::Run,
        }
    }
}

pub(super) fn view(event: impl Into<PlatformEvent>) -> HostOutput {
    HostOutput::View(event.into())
}

impl From<BrowserCommand> for HostOutput {
    fn from(command: BrowserCommand) -> Self {
        Self::Browser(command)
    }
}

impl From<TextareaCommand> for HostOutput {
    fn from(command: TextareaCommand) -> Self {
        Self::Browser(BrowserCommand::Textarea(command))
    }
}

impl From<AriaMutation> for HostOutput {
    fn from(mutation: AriaMutation) -> Self {
        Self::Browser(BrowserCommand::Aria(mutation))
    }
}
