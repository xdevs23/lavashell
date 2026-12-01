// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod external_image;
mod surface_key;
mod unique_id;

pub use external_image::ExternalImageId;
pub use surface_key::SurfaceKey;
pub use unique_id::UniqueId;

#[cfg(test)]
mod tests;
