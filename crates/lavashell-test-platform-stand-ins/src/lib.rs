// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod links;
mod no_backend;
mod no_control;

pub use links::{connection_without_outputs, links_discarding_reports};
pub use no_backend::NoBackend;
pub use no_control::NoControl;
