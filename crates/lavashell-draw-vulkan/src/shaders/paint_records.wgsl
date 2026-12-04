// SPDX-License-Identifier: GPL-3.0-only
fn paint_at(index: u32) -> vec4<f32> {
    return bitcast<vec4<f32>>(paint_words[index]);
}
