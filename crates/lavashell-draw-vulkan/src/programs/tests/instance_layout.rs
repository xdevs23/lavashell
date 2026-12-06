// SPDX-License-Identifier: GPL-3.0-only
use super::{Program, ShaderGroup, VulkanDrawError};
use crate::error::CountedValue;
use crate::records::{InstanceRecord, words_of};
use naga::{Expression, Literal, Module};

fn u32_constant(module: &Module, name: &str) -> Option<u32> {
    (module.constants.iter())
        .filter(|(_, constant)| constant.name.as_deref() == Some(name))
        .find_map(
            |(_, constant)| match module.global_expressions[constant.init] {
                Expression::Literal(Literal::U32(value)) => Some(value),
                _ => None,
            },
        )
}

#[test]
fn the_instance_field_words_address_every_word_of_an_instance_record_once()
-> Result<(), VulkanDrawError> {
    let module = Program::parse_draw(ShaderGroup::full())?.module;
    let record_words = u32::try_from(words_of::<InstanceRecord>())
        .map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?;
    assert_eq!(u32_constant(&module, "INSTANCE_WORDS"), Some(record_words));
    let fields = [
        "INSTANCE_QUAD",
        "INSTANCE_CLIP_BOUNDS",
        "INSTANCE_COLOR",
        "INSTANCE_SHAPE",
        "INSTANCE_CLIPS",
        "INSTANCE_PAINT",
        "INSTANCE_PAINT_X",
        "INSTANCE_PAINT_Y",
        "INSTANCE_PLACEMENT",
    ];
    let words: Vec<Option<u32>> = (fields.iter())
        .map(|field| u32_constant(&module, field))
        .collect();
    let every_word: Vec<Option<u32>> = (0..record_words).map(Some).collect();
    assert_eq!(words, every_word);
    Ok(())
}
