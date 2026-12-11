// SPDX-License-Identifier: GPL-3.0-only
use rspirv::binary::ParseState;
use rspirv::dr::load_words;
use rspirv::spirv::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeQuery {
    BufferLength,
    ImageSize,
    ImageLevelSize,
    ImageLevels,
}

impl SizeQuery {
    const fn of(opcode: Op) -> Option<Self> {
        match opcode {
            Op::ArrayLength => Some(Self::BufferLength),
            Op::ImageQuerySize => Some(Self::ImageSize),
            Op::ImageQuerySizeLod => Some(Self::ImageLevelSize),
            Op::ImageQueryLevels => Some(Self::ImageLevels),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the words do not parse as SPIR-V")]
pub struct UnreadableSpirv(#[source] pub(crate) ParseState);

pub fn size_queries_in(words: &[u32]) -> Result<Vec<SizeQuery>, UnreadableSpirv> {
    let module = load_words(words).map_err(UnreadableSpirv)?;
    Ok((module.all_inst_iter())
        .filter_map(|instruction| SizeQuery::of(instruction.class.opcode))
        .collect())
}
