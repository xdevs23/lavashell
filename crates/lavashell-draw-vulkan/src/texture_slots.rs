// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::enum_with_values;
use lavashell_vulkan::{DescriptorBinding, DescriptorKind, ShaderStage, ShaderStages};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum TextureSlot {
        Layer,
        Destination,
        Mask,
        Image,
    }

    pub(crate) const ALL;
}

impl TextureSlot {
    pub(crate) const fn binding(self) -> u32 {
        match self {
            Self::Layer => 0,
            Self::Destination => 1,
            Self::Mask => 2,
            Self::Image => 3,
        }
    }

    pub(crate) fn layout_bindings() -> Vec<DescriptorBinding> {
        let fragment = ShaderStages::new([ShaderStage::Fragment]);
        (Self::ALL.into_iter())
            .map(|slot| DescriptorBinding {
                binding: slot.binding(),
                kind: DescriptorKind::SampledImage,
                stages: fragment,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
