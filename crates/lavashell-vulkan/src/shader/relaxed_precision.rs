// SPDX-License-Identifier: GPL-3.0-only
mod index;
mod taint;
mod types;

use index::{FieldKey, FieldSource, ModuleIndex};
use rspirv::binary::{Assemble, ParseState};
use rspirv::dr::{Instruction, Operand, load_words};
use rspirv::spirv::{Decoration, Op, Word};
use std::collections::BTreeSet;
use taint::{TaintState, compute_reaches_color_output, compute_taint, pure_color_inputs};
use types::{TypeInfo, first_id, is_fragment_only, is_relaxable_image_op, is_safe_color_glsl_op};

#[derive(Debug, thiserror::Error)]
pub enum RelaxPrecisionError {
    #[error("cannot read the SPIR-V words of the shader")]
    Read(#[source] ParseState),
    #[error("only fragment shaders can relax fragment color precision")]
    NotFragmentShader,
}

#[derive(Default)]
struct RelaxedState {
    ids: BTreeSet<Word>,
    fields: BTreeSet<FieldKey>,
}

fn is_color_root(index: &ModuleIndex<'_>, id: Word, color_inputs: &BTreeSet<Word>) -> bool {
    let Some(&instruction) = index.definitions.get(&id) else {
        return false;
    };
    is_relaxable_image_op(instruction.class.opcode)
        || (instruction.class.opcode == Op::Load
            && first_id(&instruction.operands).is_some_and(|ptr| color_inputs.contains(&ptr)))
}

fn initial_candidates(
    index: &ModuleIndex<'_>,
    coord_taint: &TaintState,
    color_inputs: &BTreeSet<Word>,
) -> RelaxedState {
    let mut state = RelaxedState::default();

    for (&var_id, local) in &index.local_vars {
        if !local.escaped
            && !local.stores.is_empty()
            && index.types.is_vec4(local.pointee)
            && !coord_taint.ids.contains(&var_id)
        {
            state.ids.extend([var_id]);
        }
    }

    for (id, instruction) in index.all_instructions() {
        if coord_taint.ids.contains(&id) {
            continue;
        }
        let Some(ty) = instruction.result_type else {
            continue;
        };
        if let Some(members) = index.types.structs.get(&ty) {
            for (member_idx, &member_ty) in members.iter().enumerate() {
                if let Ok(field) = u32::try_from(member_idx)
                    && index.types.is_vec4(member_ty)
                    && !coord_taint.fields.contains(&(id, field))
                {
                    state.fields.extend([(id, field)]);
                }
            }
            continue;
        }
        if is_candidate_instruction(index, instruction, ty, color_inputs) {
            state.ids.extend([id]);
        }
    }

    state
}

fn is_candidate_instruction(
    index: &ModuleIndex<'_>,
    instruction: &Instruction,
    ty: Word,
    color_inputs: &BTreeSet<Word>,
) -> bool {
    let opcode = instruction.class.opcode;
    if is_relaxable_image_op(opcode) {
        return index.types.is_vec4(ty);
    }
    match opcode {
        Op::FunctionParameter | Op::FunctionCall => index.types.is_vec4(ty),
        Op::Load => {
            index.types.is_vec4(ty)
                && first_id(&instruction.operands).is_some_and(|pointer| {
                    color_inputs.contains(&pointer)
                        || index
                            .local_vars
                            .get(&pointer)
                            .is_some_and(|local| !local.escaped)
                })
        }
        Op::FMul
        | Op::FAdd
        | Op::FSub
        | Op::FNegate
        | Op::CompositeExtract
        | Op::Select
        | Op::Phi
        | Op::CopyObject => index.types.is_color_float(ty),
        Op::VectorTimesScalar
        | Op::CompositeConstruct
        | Op::CompositeInsert
        | Op::VectorShuffle => index.types.is_color_vector(ty),
        Op::ExtInst => {
            index.types.is_color_float(ty)
                && index
                    .types
                    .glsl_op(instruction)
                    .is_some_and(is_safe_color_glsl_op)
        }
        _ => false,
    }
}

impl RelaxedState {
    fn source_supported(&self, index: &ModuleIndex<'_>, source: &FieldSource) -> bool {
        match *source {
            FieldSource::Id(id) => index.is_const(id) || self.ids.contains(&id),
            FieldSource::Field((struct_id, field)) => {
                index.is_const(struct_id) || self.fields.contains(&(struct_id, field))
            }
        }
    }

    fn source_seeded(&self, source: &FieldSource) -> bool {
        match *source {
            FieldSource::Id(id) => self.ids.contains(&id),
            FieldSource::Field(key) => self.fields.contains(&key),
        }
    }

    fn prune(&mut self, index: &ModuleIndex<'_>, color_inputs: &BTreeSet<Word>) {
        let mut changed = true;
        while changed {
            changed = false;

            let ids: Vec<Word> = self.ids.iter().copied().collect();
            for id in ids {
                let supported = is_color_root(index, id, color_inputs)
                    || index.color_sources(id).is_some_and(|sources| {
                        sources
                            .iter()
                            .all(|source| self.source_supported(index, source))
                    });
                if !supported {
                    changed |= self.ids.remove(&id);
                }
            }

            let fields: Vec<FieldKey> = self.fields.iter().copied().collect();
            for (struct_id, field) in fields {
                let supported = index
                    .field_sources(struct_id, field)
                    .is_some_and(|sources| {
                        sources
                            .iter()
                            .all(|source| self.source_supported(index, source))
                    });
                if !supported {
                    changed |= self.fields.remove(&(struct_id, field));
                }
            }
        }
    }
}

fn filter_seed_reachable(
    index: &ModuleIndex<'_>,
    candidates: &RelaxedState,
    color_inputs: &BTreeSet<Word>,
) -> BTreeSet<Word> {
    let mut seeded = RelaxedState::default();

    for &id in &candidates.ids {
        if is_color_root(index, id, color_inputs) {
            seeded.ids.extend([id]);
        }
    }

    let mut changed = true;
    while changed {
        changed = false;

        for &id in &candidates.ids {
            if seeded.ids.contains(&id) {
                continue;
            }
            let reaches = index
                .color_sources(id)
                .is_some_and(|sources| sources.iter().any(|source| seeded.source_seeded(source)));
            if reaches {
                changed |= seeded.ids.insert(id);
            }
        }

        for &(struct_id, field) in &candidates.fields {
            if seeded.fields.contains(&(struct_id, field)) {
                continue;
            }
            let reaches = index
                .field_sources(struct_id, field)
                .is_some_and(|sources| sources.iter().any(|source| seeded.source_seeded(source)));
            if reaches {
                changed |= seeded.fields.insert((struct_id, field));
            }
        }
    }

    seeded.ids
}

pub(super) fn relax_fragment_color_words(words: &[u32]) -> Result<Vec<u32>, RelaxPrecisionError> {
    let mut module = load_words(words).map_err(RelaxPrecisionError::Read)?;
    if !is_fragment_only(&module) {
        return Err(RelaxPrecisionError::NotFragmentShader);
    }
    let Some(types) = TypeInfo::from_module(&module) else {
        return Ok(words.to_vec());
    };
    let index = ModuleIndex::build(&module, types);
    let coord_taint = compute_taint(&module, &index, false);
    let comparison_taint = compute_taint(&module, &index, true);
    let reaches_output = compute_reaches_color_output(&index);
    let color_inputs = pure_color_inputs(&index, &comparison_taint, &reaches_output);

    let mut candidates = initial_candidates(&index, &coord_taint, &color_inputs);
    candidates.prune(&index, &color_inputs);
    let mut to_decorate = filter_seed_reachable(&index, &candidates, &color_inputs);
    to_decorate.extend(index.color_outputs.iter().copied());

    let new_decorations: Vec<Word> = to_decorate
        .into_iter()
        .filter(|id| !index.existing_relaxed.contains(id))
        .collect();
    if new_decorations.is_empty() {
        return Ok(words.to_vec());
    }
    for id in new_decorations {
        module.annotations.push(Instruction::new(
            Op::Decorate,
            None,
            None,
            vec![
                Operand::IdRef(id),
                Operand::Decoration(Decoration::RelaxedPrecision),
            ],
        ));
    }
    Ok(module.assemble())
}

#[cfg(test)]
mod tests;
