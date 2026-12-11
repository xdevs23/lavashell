// SPDX-License-Identifier: GPL-3.0-only
use crate::UnreadableSpirv;
use rspirv::dr::{Instruction, Module, Operand, load_words};
use rspirv::spirv::{Decoration, GlslStd450Op, Op, StorageClass, Word};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelaxedPrecisionViolation {
    ForbiddenOpcode(Op),
    Vec2Result(Op),
    UnexpectedVariableClass(Option<StorageClass>),
    BuiltinVariableDecorated,
    BufferOrHandleLoad(StorageClass),
    CoordinateOperandDecorated { consumer: Op, producer: Op },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelaxedOpKind {
    ImageSampleOrFetch,
    ColorArithmetic,
    CompositeExtract,
    FunctionCall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelaxedPrecisionAudit {
    pub decorated_count: usize,
    pub decorated_output_vars: usize,
    pub decorated_input_loads: usize,
    pub op_kinds: BTreeSet<RelaxedOpKind>,
    pub violations: Vec<RelaxedPrecisionViolation>,
}

fn relaxed_ids(module: &Module) -> BTreeSet<Word> {
    module
        .annotations
        .iter()
        .filter_map(|annotation| match annotation.operands.as_slice() {
            [
                Operand::IdRef(target),
                Operand::Decoration(Decoration::RelaxedPrecision),
            ] if annotation.class.opcode == Op::Decorate => Some(*target),
            _ => None,
        })
        .collect()
}

fn builtin_ids(module: &Module) -> BTreeSet<Word> {
    module
        .annotations
        .iter()
        .filter_map(|annotation| match annotation.operands.as_slice() {
            [
                Operand::IdRef(target),
                Operand::Decoration(Decoration::BuiltIn),
                ..,
            ] if annotation.class.opcode == Op::Decorate => Some(*target),
            _ => None,
        })
        .collect()
}

fn definitions(module: &Module) -> BTreeMap<Word, &Instruction> {
    let mut map = BTreeMap::new();
    for inst in &module.types_global_values {
        if let Some(id) = inst.result_id {
            map.extend([(id, inst)]);
        }
    }
    for function in &module.functions {
        for param in &function.parameters {
            if let Some(id) = param.result_id {
                map.extend([(id, param)]);
            }
        }
        for block in &function.blocks {
            for inst in &block.instructions {
                if let Some(id) = inst.result_id {
                    map.extend([(id, inst)]);
                }
            }
        }
    }
    map
}

fn storage_class_of(defs: &BTreeMap<Word, &Instruction>, var_id: Word) -> Option<StorageClass> {
    let ptr_ty = defs.get(&var_id)?.result_type?;
    let ptr_inst = defs.get(&ptr_ty)?;
    match ptr_inst.operands.as_slice() {
        [Operand::StorageClass(class), Operand::IdRef(..)]
            if ptr_inst.class.opcode == Op::TypePointer =>
        {
            Some(*class)
        }
        _ => None,
    }
}

fn is_vec2_type(module: &Module, ty: Word) -> bool {
    module.types_global_values.iter().any(|inst| {
        inst.result_id == Some(ty)
            && inst.class.opcode == Op::TypeVector
            && matches!(
                inst.operands.as_slice(),
                [Operand::IdRef(..), Operand::LiteralBit32(2)]
            )
    })
}

fn glsl_std_450_id(module: &Module) -> Option<Word> {
    module.ext_inst_imports.iter().find_map(|inst| {
        let is_glsl = matches!(
            inst.operands.as_slice(),
            [Operand::LiteralString(name)] if name == "GLSL.std.450"
        );
        is_glsl.then_some(inst.result_id).flatten()
    })
}

fn is_coordinate_consumer(glsl_id: Option<Word>, inst: &Instruction) -> Option<&[Operand]> {
    match inst.class.opcode {
        Op::ImageSampleImplicitLod
        | Op::ImageSampleExplicitLod
        | Op::ImageSampleDrefImplicitLod
        | Op::ImageSampleDrefExplicitLod
        | Op::ImageSampleProjImplicitLod
        | Op::ImageSampleProjExplicitLod
        | Op::ImageSampleProjDrefImplicitLod
        | Op::ImageSampleProjDrefExplicitLod
        | Op::ImageFetch
        | Op::ImageRead
        | Op::ImageGather
        | Op::ImageDrefGather => inst.operands.get(1..),
        Op::ConvertFToS | Op::ConvertFToU | Op::Bitcast => Some(&inst.operands),
        Op::ExtInst => match inst.operands.as_slice() {
            [
                Operand::IdRef(set),
                Operand::LiteralExtInstInteger(op),
                rest @ ..,
            ] if Some(*set) == glsl_id
                && GlslStd450Op::from_u32(*op).is_some_and(|glsl| {
                    matches!(
                        glsl,
                        GlslStd450Op::Floor
                            | GlslStd450Op::Ceil
                            | GlslStd450Op::Trunc
                            | GlslStd450Op::Round
                            | GlslStd450Op::RoundEven
                            | GlslStd450Op::Fract
                            | GlslStd450Op::Length
                            | GlslStd450Op::Distance
                            | GlslStd450Op::Normalize
                            | GlslStd450Op::Sin
                            | GlslStd450Op::Cos
                            | GlslStd450Op::Tan
                            | GlslStd450Op::Asin
                            | GlslStd450Op::Acos
                            | GlslStd450Op::Atan
                            | GlslStd450Op::Atan2
                    )
                }) =>
            {
                Some(rest)
            }
            _ => None,
        },
        _ => None,
    }
}

fn collect_coordinate_violations(
    module: &Module,
    glsl_id: Option<Word>,
    relaxed: &BTreeSet<Word>,
    defs: &BTreeMap<Word, &Instruction>,
    violations: &mut Vec<RelaxedPrecisionViolation>,
) {
    for function in &module.functions {
        for block in &function.blocks {
            for inst in &block.instructions {
                let Some(operands) = is_coordinate_consumer(glsl_id, inst) else {
                    continue;
                };
                for operand in operands {
                    if let Some(id) = operand.id_ref_any()
                        && relaxed.contains(&id)
                        && let Some(&producer) = defs.get(&id)
                    {
                        violations.push(RelaxedPrecisionViolation::CoordinateOperandDecorated {
                            consumer: inst.class.opcode,
                            producer: producer.class.opcode,
                        });
                    }
                }
            }
        }
    }
}

pub fn inspect_relaxed_precision(words: &[u32]) -> Result<RelaxedPrecisionAudit, UnreadableSpirv> {
    let module = load_words(words).map_err(UnreadableSpirv)?;
    let relaxed = relaxed_ids(&module);
    let builtins = builtin_ids(&module);
    let defs = definitions(&module);
    let glsl_id = glsl_std_450_id(&module);

    let mut decorated_output_vars = 0;
    let mut decorated_input_loads = 0;
    let mut op_kinds = BTreeSet::new();
    let mut violations = Vec::new();

    for &id in &relaxed {
        let Some(&inst) = defs.get(&id) else {
            continue;
        };
        let opcode = inst.class.opcode;
        if matches!(
            opcode,
            Op::ImageSampleImplicitLod | Op::ImageSampleExplicitLod | Op::ImageFetch
        ) {
            op_kinds.extend([RelaxedOpKind::ImageSampleOrFetch]);
        }
        if matches!(
            opcode,
            Op::FAdd | Op::FSub | Op::FMul | Op::VectorTimesScalar
        ) {
            op_kinds.extend([RelaxedOpKind::ColorArithmetic]);
        }
        if opcode == Op::CompositeExtract {
            op_kinds.extend([RelaxedOpKind::CompositeExtract]);
        }
        if opcode == Op::FunctionCall {
            op_kinds.extend([RelaxedOpKind::FunctionCall]);
        }
        if matches!(
            opcode,
            Op::FDiv
                | Op::FRem
                | Op::FMod
                | Op::Bitcast
                | Op::ConvertFToS
                | Op::ConvertFToU
                | Op::ConvertSToF
                | Op::ConvertUToF
                | Op::Dot
                | Op::AccessChain
                | Op::InBoundsAccessChain
                | Op::PtrAccessChain
        ) {
            violations.push(RelaxedPrecisionViolation::ForbiddenOpcode(opcode));
        }
        if inst.result_type.is_some_and(|ty| is_vec2_type(&module, ty)) {
            violations.push(RelaxedPrecisionViolation::Vec2Result(opcode));
        }
        if builtins.contains(&id) {
            violations.push(RelaxedPrecisionViolation::BuiltinVariableDecorated);
        }
        if opcode == Op::Variable {
            match storage_class_of(&defs, id) {
                Some(StorageClass::Output) => decorated_output_vars += 1,
                Some(StorageClass::Function) => {}
                other => violations.push(RelaxedPrecisionViolation::UnexpectedVariableClass(other)),
            }
        }
        if opcode == Op::Load
            && let Some(ptr) = inst.operands.first().and_then(Operand::id_ref_any)
        {
            if builtins.contains(&ptr) {
                violations.push(RelaxedPrecisionViolation::BuiltinVariableDecorated);
            }
            match storage_class_of(&defs, ptr) {
                Some(StorageClass::Input) => decorated_input_loads += 1,
                Some(
                    class @ (StorageClass::StorageBuffer
                    | StorageClass::Uniform
                    | StorageClass::PushConstant
                    | StorageClass::UniformConstant),
                ) => violations.push(RelaxedPrecisionViolation::BufferOrHandleLoad(class)),
                _ => {}
            }
        }
    }

    collect_coordinate_violations(&module, glsl_id, &relaxed, &defs, &mut violations);

    Ok(RelaxedPrecisionAudit {
        decorated_count: relaxed.len(),
        decorated_output_vars,
        decorated_input_loads,
        op_kinds,
        violations,
    })
}
