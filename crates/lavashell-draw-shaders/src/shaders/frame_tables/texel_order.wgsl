// SPDX-License-Identifier: GPL-3.0-only
fn drawn_instance(drawn: u32) -> u32 {
    let texel = drawn / TEXEL_TABLE_WORDS_PER_TEXEL;
    let words = textureLoad(instance_order, texel_table_texel(texel, textureDimensions(instance_order).x), 0);
    return words[drawn % TEXEL_TABLE_WORDS_PER_TEXEL];
}
