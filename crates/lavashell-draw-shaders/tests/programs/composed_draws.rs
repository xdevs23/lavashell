// SPDX-License-Identifier: GPL-3.0-only
use super::count_call_paths;
use lavashell_draw_shaders::{DrawShaderError, Program, ShaderGroup, ShaderTarget};
use lavashell_test_draw_programs::composed_draws;
use naga::{Module, ResourceBinding};
use std::collections::{BTreeSet, HashMap, HashSet};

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
fn no_composed_module_holds_a_function_of_an_absent_feature() -> Result<(), DrawShaderError> {
    let mut unreachable = Vec::new();
    for program in composed_draws(ShaderTarget::VULKAN)? {
        let reachable = reachable_functions(program.module());
        unreachable.extend(
            (program.module().functions.iter())
                .map(|(_, function)| function.name.clone())
                .filter(|name| !reachable.contains(name))
                .map(|name| (program.id(), name)),
        );
    }
    assert_eq!(unreachable, Vec::new());
    Ok(())
}

fn read_bindings(program: &Program) -> Result<HashMap<String, BTreeSet<String>>, DrawShaderError> {
    (program.module().entry_points.iter())
        .map(|entry| {
            let alone = program.entry_point(&entry.name)?;
            let uses = alone.info().get_entry_point(0);
            let read = (alone.module().global_variables.iter())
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
fn every_composed_entry_reads_a_subset_of_the_full_interface() -> Result<(), DrawShaderError> {
    let target = ShaderTarget::VULKAN;
    let full = Program::parse_draw(ShaderGroup::full(), target)?;
    let full_reads = read_bindings(&full)?;
    for program in composed_draws(target)? {
        let reads = read_bindings(&program)?;
        let entries: BTreeSet<_> = reads.keys().collect();
        assert_eq!(entries, full_reads.keys().collect(), "{:?}", program.id());
        for (entry, read) in &reads {
            assert!(
                read.is_subset(&full_reads[entry]),
                "{:?} {entry} {read:?}",
                program.id()
            );
        }
    }
    Ok(())
}
