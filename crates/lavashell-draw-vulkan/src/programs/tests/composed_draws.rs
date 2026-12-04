// SPDX-License-Identifier: GPL-3.0-only
use super::{Program, ShaderGroup, VulkanDrawError, composed_draws, count_call_paths};
use naga::valid::{Capabilities, ModuleInfo, ValidationError, ValidationFlags, Validator};
use naga::{Module, ResourceBinding, WithSpan};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Debug, thiserror::Error)]
enum ComposedDrawFailure {
    #[error(transparent)]
    Program(#[from] VulkanDrawError),
    #[error("naga refuses a composed draw module")]
    Validate(#[from] Box<WithSpan<ValidationError>>),
}

fn reachable_functions(module: &Module) -> HashSet<Option<String>> {
    let mut paths = HashMap::new();
    for entry in &module.entry_points {
        count_call_paths(module, &entry.function.body, 1, &mut paths);
    }
    (paths.into_keys())
        .map(|function| module.functions[function].name.clone())
        .collect()
}

#[test]
fn no_composed_module_holds_a_function_of_an_absent_feature() -> Result<(), ComposedDrawFailure> {
    let mut unreachable = Vec::new();
    for program in composed_draws()? {
        let reachable = reachable_functions(&program.module);
        unreachable.extend(
            (program.module.functions.iter())
                .map(|(_, function)| function.name.clone())
                .filter(|name| !reachable.contains(name))
                .map(|name| (program.program, name)),
        );
    }
    assert_eq!(unreachable, Vec::new());
    Ok(())
}

fn entry_info(module: &Module, entry: &str) -> Result<ModuleInfo, ComposedDrawFailure> {
    let mut alone = module.clone();
    alone.entry_points.retain(|kept| kept.name == entry);
    let capabilities = Capabilities::PUSH_CONSTANT | Capabilities::DUAL_SOURCE_BLENDING;
    Ok(
        (Validator::new(ValidationFlags::all(), capabilities).validate(&alone))
            .map_err(Box::new)?,
    )
}

fn read_bindings(
    module: &Module,
) -> Result<HashMap<String, BTreeSet<String>>, ComposedDrawFailure> {
    (module.entry_points.iter())
        .map(|entry| {
            let info = entry_info(module, &entry.name)?;
            let uses = info.get_entry_point(0);
            let read = (module.global_variables.iter())
                .filter(|&(handle, _)| !uses[handle].is_empty())
                .map(|(_, global)| match &global.binding {
                    Some(ResourceBinding { group, binding }) => format!("{group}:{binding}"),
                    None => format!("{:?}", global.name),
                })
                .collect();
            Ok((entry.name.clone(), read))
        })
        .collect()
}

#[test]
fn every_composed_entry_reads_a_subset_of_the_full_interface() -> Result<(), ComposedDrawFailure> {
    let full = Program::parse_draw(ShaderGroup::full())?;
    let full_reads = read_bindings(&full.module)?;
    for program in composed_draws()? {
        let reads = read_bindings(&program.module)?;
        let entries: BTreeSet<_> = reads.keys().collect();
        assert_eq!(
            entries,
            full_reads.keys().collect(),
            "{:?}",
            program.program
        );
        for (entry, read) in &reads {
            assert!(
                read.is_subset(&full_reads[entry]),
                "{:?} {entry} {read:?}",
                program.program
            );
        }
    }
    Ok(())
}
