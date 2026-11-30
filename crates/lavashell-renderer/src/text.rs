// SPDX-License-Identifier: GPL-3.0-only
mod painting;
mod policy;
mod shaper;

pub(crate) use painting::{PlacedRun, RunRequest, TextPainting};
pub(crate) use policy::ScopeTarget;
pub(crate) use shaper::WeightRendering;

pub use policy::{
    DestinationOpacity, PixelGeometry, TextAntialiasing, TextConfiguration, TextDestination,
    TextRendering,
};
pub(crate) use shaper::failure_of;
pub use shaper::{Shaper, SurfaceText};
