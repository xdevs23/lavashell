// SPDX-License-Identifier: GPL-3.0-only
pub const PATH_TILE_PIXELS: u32 = 16;
pub const FIELD_TILE_PIXELS: u32 = PATH_TILE_PIXELS;
pub const FIELD_TILE_LEVELS: u32 = FIELD_TILE_PIXELS.trailing_zeros();
pub const BLENDED_MEMBER_COUNT: usize = 2;

const _: () = assert!(FIELD_TILE_PIXELS.is_power_of_two());
