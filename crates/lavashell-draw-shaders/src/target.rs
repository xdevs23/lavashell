// SPDX-License-Identifier: GPL-3.0-only
use crate::bindings::ShaderResource;
use crate::blend_route::DualSource;
use crate::frame_tables::FrameStorage;
use naga::compact::{KeepUnused, compact};
use naga::valid::Capabilities;
use naga::{AddressSpace, Binding, EntryPoint, Module, ResourceBinding, TypeInner, UniqueArena};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConstantsBinding {
    PushConstant,
    Uniform { group: u32, binding: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipY {
    RowZeroAtMinusOne,
    RowZeroAtPlusOne,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShaderTarget {
    pub frame_storage: FrameStorage,
    pub constants: ConstantsBinding,
    pub clip_y: ClipY,
    pub dual_source: DualSource,
}

impl ConstantsBinding {
    const fn capabilities(self) -> Capabilities {
        match self {
            Self::PushConstant => Capabilities::PUSH_CONSTANT,
            Self::Uniform { .. } => Capabilities::empty(),
        }
    }

    fn bind(self, module: &mut Module) {
        let Self::Uniform { group, binding } = self else {
            return;
        };
        let pushed = (module.global_variables.iter_mut())
            .map(|(_, variable)| variable)
            .filter(|variable| variable.space == AddressSpace::PushConstant);
        for variable in pushed {
            variable.space = AddressSpace::Uniform;
            variable.binding = Some(ResourceBinding { group, binding });
        }
    }
}

impl ClipY {
    pub(crate) const fn of_row_zero(self) -> f64 {
        match self {
            Self::RowZeroAtMinusOne => -1.0,
            Self::RowZeroAtPlusOne => 1.0,
        }
    }
}

fn writes_a_second_source(types: &UniqueArena<naga::Type>, entry: &EntryPoint) -> bool {
    let Some(result) = &entry.function.result else {
        return false;
    };
    match &types[result.ty].inner {
        TypeInner::Struct { members, .. } => (members.iter()).any(|member| {
            matches!(
                member.binding,
                Some(Binding::Location {
                    blend_src: Some(_),
                    ..
                })
            )
        }),
        _ => false,
    }
}

impl DualSource {
    fn keep_expressible_entry_points(self, module: &mut Module) {
        if self == Self::Supported {
            return;
        }
        (module.entry_points).retain(|entry| !writes_a_second_source(&module.types, entry));
        compact(module, KeepUnused::No);
    }
}

impl ShaderTarget {
    pub const VULKAN: Self = Self {
        frame_storage: FrameStorage::StorageBuffer,
        constants: ConstantsBinding::PushConstant,
        clip_y: ClipY::RowZeroAtMinusOne,
        dual_source: DualSource::Supported,
    };

    #[must_use]
    pub const fn webgpu(dual_source: DualSource) -> Self {
        let constants = ShaderResource::UniformConstants.binding();
        Self {
            frame_storage: FrameStorage::StorageBuffer,
            constants: ConstantsBinding::Uniform {
                group: constants.group,
                binding: constants.binding,
            },
            clip_y: ClipY::RowZeroAtPlusOne,
            dual_source,
        }
    }

    #[must_use]
    pub const fn webgl2(constants: ResourceBinding, dual_source: DualSource) -> Self {
        Self {
            frame_storage: FrameStorage::TexelTable,
            constants: ConstantsBinding::Uniform {
                group: constants.group,
                binding: constants.binding,
            },
            clip_y: ClipY::RowZeroAtMinusOne,
            dual_source,
        }
    }

    pub fn capabilities(self) -> Capabilities {
        self.constants.capabilities() | self.dual_source.capabilities()
    }

    pub(crate) fn adapt_module(self, module: &mut Module) {
        self.constants.bind(module);
        self.dual_source.keep_expressible_entry_points(module);
    }
}
