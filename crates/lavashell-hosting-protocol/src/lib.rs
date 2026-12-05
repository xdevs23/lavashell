// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod fields;
mod frame;
mod header;
mod reader;
mod writer;

pub use fields::{Fields, FieldsDecodeError};
pub use frame::Frame;
pub use reader::{FrameReadError, FrameReader};
pub use writer::{FrameWriteError, FrameWriter};

#[cfg(test)]
mod tests;
