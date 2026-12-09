// SPDX-License-Identifier: GPL-3.0-only
fn frame_word(index: u32) -> vec4<u32> {
    return textureLoad(frame_words, texel_table_texel(index, textureDimensions(frame_words).x), 0);
}
