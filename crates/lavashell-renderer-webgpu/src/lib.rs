// SPDX-License-Identifier: GPL-3.0-only
#![cfg(target_arch = "wasm32")]
#![forbid(unsafe_code)]

pub mod register;

mod backend;
mod error;
mod state;

pub use backend::WebGpuBackend;
pub use error::{CommitError, DrawError, StateError};
pub use state::WebGpuRendererState;
