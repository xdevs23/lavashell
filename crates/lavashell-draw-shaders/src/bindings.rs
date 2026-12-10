// SPDX-License-Identifier: GPL-3.0-only
use lavashell_enum_values::enum_with_values;
use naga::ResourceBinding;

pub const FRAME_GROUP: u32 = 0;
pub const TEXTURE_GROUP: u32 = 1;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum TextureSlot {
        Layer,
        Destination,
        Mask,
        Image,
    }

    pub const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderResource {
    FrameWords,
    InstanceOrder,
    UniformConstants,
    Texture(TextureSlot),
    LinearSampler,
    ExternalImage,
    ExternalSampler,
    SourceImage,
    SourceWords,
    SourceSampler,
}

impl TextureSlot {
    #[must_use]
    pub const fn binding(self) -> u32 {
        ShaderResource::Texture(self).binding().binding
    }
}

impl ShaderResource {
    #[must_use]
    pub const fn binding(self) -> ResourceBinding {
        let (group, binding) = match self {
            Self::FrameWords | Self::SourceImage => (FRAME_GROUP, 0),
            Self::InstanceOrder | Self::SourceWords => (FRAME_GROUP, 1),
            Self::UniformConstants => (FRAME_GROUP, 2),
            Self::SourceSampler => (FRAME_GROUP, 3),
            Self::Texture(TextureSlot::Layer) => (TEXTURE_GROUP, 0),
            Self::Texture(TextureSlot::Destination) => (TEXTURE_GROUP, 1),
            Self::Texture(TextureSlot::Mask) => (TEXTURE_GROUP, 2),
            Self::Texture(TextureSlot::Image) => (TEXTURE_GROUP, 3),
            Self::LinearSampler => (TEXTURE_GROUP, 4),
            Self::ExternalImage => (TEXTURE_GROUP, 5),
            Self::ExternalSampler => (TEXTURE_GROUP, 6),
        };
        ResourceBinding { group, binding }
    }
}

#[cfg(test)]
mod tests;
