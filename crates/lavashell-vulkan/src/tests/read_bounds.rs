// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_test_ash::{SizeQuery, size_queries_in};
use rspirv::dr::{Instruction, Operand, load_words};
use rspirv::spirv::{GlslStd450Op, Op, StorageClass, Word};
use std::collections::{BTreeSet, HashMap, HashSet};

const READS: &str = "
@group(0) @binding(0) var<storage, read> words: array<vec4<u32>>;
@group(0) @binding(1) var loaded: texture_2d<f32>;

@fragment
fn fs_read(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(floor(position.xy));
    let word = words[u32(pixel.x)][u32(pixel.y)];
    var taps = array<f32, 3>(0.25, 0.5, 0.25);
    return textureLoad(loaded, pixel, i32(word)) * taps[word] * position[word];
}

@fragment
fn fs_sizes() -> @location(0) vec4<f32> {
    let extent = vec2<f32>(textureDimensions(loaded));
    return vec4<f32>(f32(arrayLength(&words)), extent, f32(textureNumLevels(loaded)));
}
";

fn words(entry_point: &str) -> Result<ValidatedShaderWords, TestError> {
    let module = naga::front::wgsl::parse_str(READS).map_err(TestError::ParseShader)?;
    Ok(ValidatedShaderWords::compile(
        &module,
        ShaderStage::Fragment,
        entry_point,
    )?)
}

fn compiled(entry_point: &str) -> Result<rspirv::dr::Module, TestError> {
    load_words(words(entry_point)?.words()).map_err(TestError::ReadSpirv)
}

fn size_queries(entry_point: &str) -> Result<HashSet<SizeQuery>, TestError> {
    let queries = size_queries_in(words(entry_point)?.words())?;
    Ok(queries.into_iter().collect())
}

fn unsigned_constants(module: &rspirv::dr::Module) -> HashMap<Word, u32> {
    (module.types_global_values.iter())
        .filter(|instruction| instruction.class.opcode == Op::Constant)
        .filter_map(
            |instruction| match (instruction.result_id, instruction.operands.first()) {
                (Some(id), Some(Operand::LiteralBit32(value))) => Some((id, *value)),
                _ => None,
            },
        )
        .collect()
}

fn unsigned_minimum_limit(
    instruction: &Instruction,
    constants: &HashMap<Word, u32>,
) -> Option<u32> {
    match instruction.operands.as_slice() {
        [
            Operand::IdRef(_),
            Operand::LiteralExtInstInteger(number),
            Operand::IdRef(_),
            Operand::IdRef(limit),
        ] if GlslStd450Op::from_u32(*number) == Some(GlslStd450Op::UMin) => {
            constants.get(limit).copied()
        }
        _ => None,
    }
}

#[test]
fn a_shader_reading_a_buffer_and_an_image_at_dynamic_places_queries_only_the_image_it_clamps_the_load_to()
-> Result<(), TestError> {
    let expected = HashSet::from([SizeQuery::ImageLevelSize, SizeQuery::ImageLevels]);
    assert_eq!(size_queries("fs_read")?, expected);
    Ok(())
}

#[test]
fn a_shader_querying_buffer_and_image_sizes_shows_each_query_to_the_size_query_detector()
-> Result<(), TestError> {
    let expected = HashSet::from([
        SizeQuery::BufferLength,
        SizeQuery::ImageLevelSize,
        SizeQuery::ImageLevels,
    ]);
    assert_eq!(size_queries("fs_sizes")?, expected);
    Ok(())
}

#[test]
fn a_dynamic_index_into_a_local_array_and_vector_is_clamped_to_their_last_element()
-> Result<(), TestError> {
    let module = compiled("fs_read")?;
    let constants = unsigned_constants(&module);
    let limits: BTreeSet<u32> = (module.all_inst_iter())
        .filter(|instruction| instruction.class.opcode == Op::ExtInst)
        .filter_map(|instruction| unsigned_minimum_limit(instruction, &constants))
        .collect();
    assert_eq!(limits, BTreeSet::from([2, 3]));
    Ok(())
}

#[test]
fn a_shader_reading_a_buffer_and_an_image_keeps_the_buffer_access_and_the_image_fetch()
-> Result<(), TestError> {
    let module = compiled("fs_read")?;
    let storage_buffers: BTreeSet<Word> = (module.types_global_values.iter())
        .filter(|instruction| {
            instruction.class.opcode == Op::Variable
                && instruction.operands.first()
                    == Some(&Operand::StorageClass(StorageClass::StorageBuffer))
        })
        .filter_map(|instruction| instruction.result_id)
        .collect();
    let instructions_of = |opcode: Op| {
        (module.all_inst_iter()).filter(move |instruction| instruction.class.opcode == opcode)
    };
    assert!(instructions_of(Op::AccessChain).any(|chain| matches!(
        chain.operands.first(),
        Some(Operand::IdRef(base)) if storage_buffers.contains(base)
    )));
    assert_eq!(instructions_of(Op::ImageFetch).count(), 1);
    Ok(())
}
