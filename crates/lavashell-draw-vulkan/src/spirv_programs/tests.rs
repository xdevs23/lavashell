// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::external_layouts::EXTERNAL_PAIR;
use lavashell_draw::BlendMode;
use lavashell_draw_shaders::{
    Coverage, DrawShaderError, DualSource, ExternalBrushing, ShaderTarget,
};
use lavashell_test_draw_programs::{ProgramsFailure, every_program};
use lavashell_test_vulkan::{SpirvValError, UnreadableSpirv, validate_with_spirv_val};
use lavashell_vulkan::ShaderError;
use std::collections::HashSet;

#[derive(Debug, thiserror::Error)]
enum EntryPointWordsFailure {
    #[error(transparent)]
    Shaders(#[from] DrawShaderError),
    #[error(transparent)]
    Programs(#[from] ProgramsFailure),
    #[error(transparent)]
    Program(#[from] VulkanDrawError),
    #[error("the entry point {entry} does not compile into words")]
    Compile {
        entry: String,
        #[source]
        source: ShaderError,
    },
    #[error("the entry point {entry} runs in a stage no pipeline has")]
    Stage { entry: String },
    #[error("spirv-val refuses the words of the entry point {entry}")]
    SpirvVal {
        entry: String,
        #[source]
        source: SpirvValError,
    },
    #[error("the size queries of the entry point {entry} cannot be read")]
    SizeQueries {
        entry: String,
        #[source]
        source: UnreadableSpirv,
    },
}

fn entry_point_words(
    program: &Program,
) -> impl Iterator<Item = Result<(&str, ValidatedShaderWords), EntryPointWordsFailure>> {
    program.module().entry_points.iter().map(|entry| {
        let stage = match entry.stage {
            naga::ShaderStage::Vertex => ShaderStage::Vertex,
            naga::ShaderStage::Fragment => ShaderStage::Fragment,
            _ => {
                return Err(EntryPointWordsFailure::Stage {
                    entry: entry.name.clone(),
                });
            }
        };
        let words = ValidatedShaderWords::compile(program.module(), stage, &entry.name).map_err(
            |source| EntryPointWordsFailure::Compile {
                entry: entry.name.clone(),
                source,
            },
        )?;
        Ok((entry.name.as_str(), words))
    })
}

fn validate_every_entry_point(program: &Program) -> Result<(), EntryPointWordsFailure> {
    for compiled in entry_point_words(program) {
        let (entry, words) = compiled?;
        validate_with_spirv_val(&words).map_err(|source| EntryPointWordsFailure::SpirvVal {
            entry: entry.to_owned(),
            source,
        })?;
    }
    Ok(())
}

#[test]
fn every_entry_point_of_every_program_compiles_into_words_spirv_val_accepts()
-> Result<(), EntryPointWordsFailure> {
    every_program(ShaderTarget::VULKAN)?
        .iter()
        .try_for_each(validate_every_entry_point)
}

#[test]
fn every_external_fragment_entry_with_its_sampler_combined_passes_spirv_val()
-> Result<(), EntryPointWordsFailure> {
    let routes: HashSet<_> = (BlendMode::ALL.iter())
        .flat_map(|&mode| {
            Coverage::ALL.into_iter().flat_map(move |coverage| {
                DualSource::ALL.map(|dual_source| dual_source.route(mode, coverage))
            })
        })
        .collect();
    let entries: HashSet<_> = (ExternalBrushing::ALL.into_iter())
        .flat_map(|brushing| {
            routes
                .iter()
                .map(move |&route| brushing.fragment_entry(route))
        })
        .collect();
    let external = Program::parse_external(ShaderTarget::VULKAN)?;
    for entry in entries {
        validate_with_spirv_val(&combined_words(&external, entry, EXTERNAL_PAIR)?).map_err(
            |source| EntryPointWordsFailure::SpirvVal {
                entry: entry.to_owned(),
                source,
            },
        )?;
    }
    Ok(())
}

mod size_queries;
