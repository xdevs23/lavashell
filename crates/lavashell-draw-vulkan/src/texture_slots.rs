// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_shaders::{ShaderResource, TextureSlot};
use lavashell_enum_values::FlagSet;
use lavashell_vulkan::{DescriptorBinding, DescriptorKind, ShaderStage, ShaderStages};

pub(crate) fn texture_layout_bindings() -> Vec<DescriptorBinding> {
    let fragment = ShaderStages::new([ShaderStage::Fragment]);
    (TextureSlot::ALL.into_iter())
        .map(|slot| DescriptorBinding {
            binding: slot.binding(),
            kind: DescriptorKind::SampledImage,
            stages: fragment,
        })
        .chain([DescriptorBinding {
            binding: ShaderResource::LinearSampler.binding().binding,
            kind: DescriptorKind::Sampler,
            stages: fragment,
        }])
        .collect()
}
