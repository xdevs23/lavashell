// SPDX-License-Identifier: GPL-3.0-only
use crate::{KeyboardMode, OutputId};
use lavashell_actor::{Merge, MergeEffect};
use lavashell_core::geometry::{PixelScale, Size};
use lavashell_core::input_method::TextCommand;
use lavashell_core::output::{HdrMetadata, OutputRequest};
use lavashell_core::panel::{LayerLevel, PanelGeometry};
use lavashell_core::surface::{ConfigureToken, SurfaceId};
use lavashell_core::units::{Density, Dp};
use lavashell_core::window::{ExportedWindowIdentifier, WindowState};

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceEvent {
    Configured {
        width: Option<Dp>,
        height: Option<Dp>,
        token: Option<ConfigureToken>,
        window: Option<WindowState>,
    },
    PanelApplied(PanelGeometry),
    Closed,
    WindowLost,
    WindowExported(ExportedWindowIdentifier),
    DensityChanged(Density),
    ScaleChanged(PixelScale),
    Text(TextCommand),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SurfaceEventKey {
    Configuration,
    Export,
    Density,
    Scale,
}

impl Merge for SurfaceEvent {
    type Key = SurfaceEventKey;

    fn effect(&self) -> MergeEffect<SurfaceEventKey> {
        match self {
            Self::Configured { .. } => MergeEffect::Overwrites(SurfaceEventKey::Configuration),
            Self::PanelApplied(_) => MergeEffect::Fences(SurfaceEventKey::Configuration),
            Self::WindowExported(_) => MergeEffect::Overwrites(SurfaceEventKey::Export),
            Self::DensityChanged(_) => MergeEffect::Overwrites(SurfaceEventKey::Density),
            Self::ScaleChanged(_) => MergeEffect::Overwrites(SurfaceEventKey::Scale),
            Self::Closed | Self::WindowLost | Self::Text(_) => MergeEffect::Appends,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SurfaceRequest {
    Create {
        surface: SurfaceId,
        spec: Box<SurfaceSpec>,
    },
    Destroy(SurfaceId),
    DetachWindow(SurfaceId),
    Release(SurfaceId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CreateRefusal {
    #[error("the platform knows no output {}", .0.0)]
    UnknownOutput(OutputId),
    #[error("the output {} shows the surface {} and no second one beside it", output.0, shown.get())]
    OutputOccupied { output: OutputId, shown: SurfaceId },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceSpec {
    pub size: Size,
    pub appearance: SurfaceAppearance,
    pub role: Role,
}

impl SurfaceSpec {
    #[must_use]
    pub fn attach<C, W>(&self, surface: SurfaceId, window: W, control: C) -> Attach<C, W> {
        let alpha = if self.appearance.transparent {
            SurfaceAlpha::Transparent
        } else {
            SurfaceAlpha::Opaque
        };
        Attach {
            surface,
            window,
            alpha,
            output: self.appearance.output,
            hdr_metadata: self.appearance.hdr_metadata,
            control,
        }
    }
}

pub struct Attach<C, W> {
    pub surface: SurfaceId,
    pub window: W,
    pub alpha: SurfaceAlpha,
    pub output: OutputRequest,
    pub hdr_metadata: Option<HdrMetadata>,
    pub control: C,
}

impl<C, W> Attach<C, W> {
    pub fn map_control<D>(self, control: impl FnOnce(C) -> D) -> Attach<D, W> {
        Attach {
            surface: self.surface,
            window: self.window,
            alpha: self.alpha,
            output: self.output,
            hdr_metadata: self.hdr_metadata,
            control: control(self.control),
        }
    }

    pub fn try_map_control<D>(self, control: impl FnOnce(C) -> Option<D>) -> Option<Attach<D, W>> {
        Some(Attach {
            surface: self.surface,
            window: self.window,
            alpha: self.alpha,
            output: self.output,
            hdr_metadata: self.hdr_metadata,
            control: control(self.control)?,
        })
    }

    pub fn map_window<V>(self, window: impl FnOnce(W) -> V) -> Attach<C, V> {
        Attach {
            surface: self.surface,
            window: window(self.window),
            alpha: self.alpha,
            output: self.output,
            hdr_metadata: self.hdr_metadata,
            control: self.control,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceAlpha {
    Opaque,
    Transparent,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceAppearance {
    pub transparent: bool,
    pub output: OutputRequest,
    pub hdr_metadata: Option<HdrMetadata>,
    pub background_blur: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    Window(WindowRole),
    Panel(PanelRole),
    Lock { output: OutputId },
}

impl Role {
    #[must_use]
    pub fn output(&self) -> Option<OutputId> {
        match self {
            Self::Window(window) => window.placement.output(),
            Self::Panel(panel) => panel.output,
            Self::Lock { output } => Some(*output),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowRole {
    pub title: String,
    pub app_id: String,
    pub min_size: Option<Size>,
    pub placement: WindowPlacement,
    pub draws_decorations: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPlacement {
    Windowed,
    Fullscreen { output: Option<OutputId> },
}

impl WindowPlacement {
    #[must_use]
    pub fn output(self) -> Option<OutputId> {
        match self {
            Self::Windowed => None,
            Self::Fullscreen { output } => output,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelRole {
    pub output: Option<OutputId>,
    pub level: LayerLevel,
    pub namespace: String,
    pub geometry: PanelGeometry,
    pub keyboard: KeyboardMode,
}
