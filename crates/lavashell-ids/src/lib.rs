// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod external_image;
mod surface_key;

pub use external_image::ExternalImageId;
pub use surface_key::SurfaceKey;

#[cfg(test)]
mod tests;
