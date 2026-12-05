// SPDX-License-Identifier: GPL-3.0-only
mod painting;
mod policy;
mod shaper;

pub(crate) use painting::{PlacedRun, RunRequest, TextPainting};
pub use policy::TextConfiguration;
pub(crate) use shaper::failure_of;
pub use shaper::{Shaper, SurfaceText};
