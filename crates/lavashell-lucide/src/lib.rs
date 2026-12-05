// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

pub use encoded_icon::{EncodedIcon, Error};
pub use icons::*;

mod encoded_icon;

mod icons {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}

#[cfg(test)]
mod tests;
