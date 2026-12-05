// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub mod register;

mod encoding;
mod optics;
mod outline;
mod rounded;
mod union;

pub use encoding::EncodedBox;
pub use optics::{EncodedOptics, Optics};
pub use outline::{EncodedSegment, OutlineLens, OutlineLensParameters};
pub use rounded::{RoundedLens, RoundedLensParameters};
pub use union::{BoxUnion, UnionLens, UnionLensParameters};
