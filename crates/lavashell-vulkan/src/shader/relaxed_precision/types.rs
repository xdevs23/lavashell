// SPDX-License-Identifier: GPL-3.0-only
use rspirv::dr::{Instruction, Module, Operand};
use rspirv::spirv::{ExecutionModel, GlslStd450Op, Op, StorageClass, Word};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct TypeInfo {
    pub(super) f32_type: Word,
    pub(super) vec3_f32: BTreeSet<Word>,
    pub(super) vec4_f32: BTreeSet<Word>,
    pub(super) pointers: BTreeMap<Word, (StorageClass, Word)>,
    pub(super) structs: BTreeMap<Word, Vec<Word>>,
    pub(super) constants: BTreeSet<Word>,
    pub(super) glsl_std_450: Option<Word>,
}

impl TypeInfo {
    pub(super) fn from_module(module: &Module) -> Option<Self> {
        let mut f32_type = None;
        let mut vec3_f32 = BTreeSet::new();
        let mut vec4_f32 = BTreeSet::new();
        let mut pointers = BTreeMap::new();
        let mut structs = BTreeMap::new();
        let mut constants = BTreeSet::new();

        for instruction in &module.types_global_values {
            let Some(id) = instruction.result_id else {
                continue;
            };
            match instruction.class.opcode {
                Op::TypeFloat => {
                    if instruction.operands.as_slice() == [Operand::LiteralBit32(32)] {
                        f32_type = Some(id);
                    }
                }
                Op::TypeVector => {
                    if let [Operand::IdRef(component), Operand::LiteralBit32(count)] =
                        instruction.operands.as_slice()
                        && Some(*component) == f32_type
                    {
                        match count {
                            3 => vec3_f32.extend([id]),
                            4 => vec4_f32.extend([id]),
                            _ => {}
                        }
                    }
                }
                Op::TypePointer => {
                    if let [Operand::StorageClass(class), Operand::IdRef(pointee)] =
                        instruction.operands.as_slice()
                    {
                        pointers.extend([(id, (*class, *pointee))]);
                    }
                }
                Op::TypeStruct => {
                    let members = instruction
                        .operands
                        .iter()
                        .filter_map(Operand::id_ref_any)
                        .collect();
                    structs.extend([(id, members)]);
                }
                Op::Constant
                | Op::ConstantComposite
                | Op::ConstantNull
                | Op::Undef
                | Op::SpecConstant
                | Op::SpecConstantComposite => {
                    constants.extend([id]);
                }
                _ => {}
            }
        }

        let glsl_std_450 = module.ext_inst_imports.iter().find_map(|instruction| {
            let is_glsl = matches!(
                instruction.operands.as_slice(),
                [Operand::LiteralString(name)] if name == "GLSL.std.450"
            );
            is_glsl.then_some(instruction.result_id).flatten()
        });

        Some(Self {
            f32_type: f32_type?,
            vec3_f32,
            vec4_f32,
            pointers,
            structs,
            constants,
            glsl_std_450,
        })
    }

    pub(super) fn is_vec4(&self, ty: Word) -> bool {
        self.vec4_f32.contains(&ty)
    }

    pub(super) fn is_color_vector(&self, ty: Word) -> bool {
        self.vec4_f32.contains(&ty) || self.vec3_f32.contains(&ty)
    }

    pub(super) fn is_color_float(&self, ty: Word) -> bool {
        ty == self.f32_type || self.is_color_vector(ty)
    }

    pub(super) fn glsl_op(&self, instruction: &Instruction) -> Option<GlslStd450Op> {
        if instruction.class.opcode != Op::ExtInst {
            return None;
        }
        match instruction.operands.as_slice() {
            [Operand::IdRef(set), Operand::LiteralExtInstInteger(op), ..]
                if Some(*set) == self.glsl_std_450 =>
            {
                GlslStd450Op::from_u32(*op)
            }
            _ => None,
        }
    }
}

pub(super) fn is_fragment_only(module: &Module) -> bool {
    !module.entry_points.is_empty()
        && module.entry_points.iter().all(|entry| {
            entry.class.opcode == Op::EntryPoint
                && matches!(
                    entry.operands.first(),
                    Some(Operand::ExecutionModel(ExecutionModel::Fragment))
                )
        })
}

pub(super) fn is_safe_color_glsl_op(op: GlslStd450Op) -> bool {
    matches!(
        op,
        GlslStd450Op::FAbs
            | GlslStd450Op::FMin
            | GlslStd450Op::FMax
            | GlslStd450Op::FClamp
            | GlslStd450Op::FMix
            | GlslStd450Op::NMin
            | GlslStd450Op::NMax
            | GlslStd450Op::NClamp
    )
}

pub(super) fn is_float_comparison(op: Op) -> bool {
    matches!(
        op,
        Op::FOrdEqual
            | Op::FUnordEqual
            | Op::FOrdNotEqual
            | Op::FUnordNotEqual
            | Op::FOrdLessThan
            | Op::FUnordLessThan
            | Op::FOrdGreaterThan
            | Op::FUnordGreaterThan
            | Op::FOrdLessThanEqual
            | Op::FUnordLessThanEqual
            | Op::FOrdGreaterThanEqual
            | Op::FUnordGreaterThanEqual
    )
}

pub(super) fn is_image_sample_or_fetch(op: Op) -> bool {
    matches!(
        op,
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
            | Op::ImageDrefGather
    )
}

pub(super) fn is_relaxable_image_op(op: Op) -> bool {
    matches!(
        op,
        Op::ImageSampleImplicitLod | Op::ImageSampleExplicitLod | Op::ImageFetch
    )
}

pub(super) fn first_id(operands: &[Operand]) -> Option<Word> {
    operands.first().and_then(Operand::id_ref_any)
}

pub(super) fn id_at(operands: &[Operand], index: usize) -> Option<Word> {
    operands.get(index).and_then(Operand::id_ref_any)
}

pub(super) fn literal_u32_at(operands: &[Operand], index: usize) -> Option<u32> {
    match operands.get(index) {
        Some(Operand::LiteralBit32(value)) => Some(*value),
        _ => None,
    }
}

pub(super) fn phi_values(operands: &[Operand]) -> impl Iterator<Item = Word> + '_ {
    operands
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| pair[0].id_ref_any())
}
