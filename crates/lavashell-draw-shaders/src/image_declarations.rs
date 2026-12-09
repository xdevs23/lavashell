// SPDX-License-Identifier: GPL-3.0-only
use crate::bindings::ShaderResource;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ImageKind {
    Texture,
    Sampler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ImageDeclaration {
    variable: &'static str,
    pub(crate) resource: ShaderResource,
    kind: ImageKind,
}

impl ImageKind {
    const fn wgsl_type(self) -> &'static str {
        match self {
            Self::Texture => "texture_2d<f32>",
            Self::Sampler => "sampler",
        }
    }
}

impl ImageDeclaration {
    pub(crate) const fn texture(variable: &'static str, resource: ShaderResource) -> Self {
        Self {
            variable,
            resource,
            kind: ImageKind::Texture,
        }
    }

    pub(crate) const fn sampler(variable: &'static str, resource: ShaderResource) -> Self {
        Self {
            variable,
            resource,
            kind: ImageKind::Sampler,
        }
    }
}

impl fmt::Display for ImageDeclaration {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let naga::ResourceBinding { group, binding } = self.resource.binding();
        writeln!(
            formatter,
            "@group({group}) @binding({binding}) var {}: {};",
            self.variable,
            self.kind.wgsl_type()
        )
    }
}

pub(crate) fn image_declarations(declarations: &[ImageDeclaration]) -> String {
    declarations.iter().map(ToString::to_string).collect()
}
