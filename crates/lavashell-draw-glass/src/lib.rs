// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod encoding;
mod lens;
mod optics;
mod outline;
mod rounded;
mod union;

#[cfg(test)]
mod tests;

pub use optics::Optics;
pub use outline::OutlineLens;
pub use rounded::RoundedLens;
pub use union::{BoxUnion, UnionLens};
