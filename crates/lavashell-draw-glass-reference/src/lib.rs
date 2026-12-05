// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod encoding;
mod exact_field;
mod lens;
mod optics;
mod outline;
pub mod register;
mod rounded;
mod union;

#[cfg(test)]
mod tests;
