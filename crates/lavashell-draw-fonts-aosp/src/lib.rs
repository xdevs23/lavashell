// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
#![cfg(any(target_os = "android", test))]

mod font_matcher;
mod matched_fonts;
#[cfg(target_os = "android")]
mod ndk_matcher;
#[cfg(target_os = "android")]
pub mod register;
mod system_family;
