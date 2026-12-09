// SPDX-License-Identifier: GPL-3.0-only
fn texel_table_texel(index: u32, width: u32) -> vec2<i32> {
    return vec2<i32>(i32(index % width), i32(index / width));
}
