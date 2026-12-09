// SPDX-License-Identifier: GPL-3.0-only
use crate::programs::ShaderProgram;
use lavashell_draw::ScalarError;
use naga::WithSpan;
use naga::valid::ValidationError;
use std::num::TryFromIntError;

#[derive(Debug, thiserror::Error)]
pub enum DrawShaderError {
    #[error("the shader constant {name} is outside the range of a 32-bit float")]
    ShaderConstant {
        name: &'static str,
        #[source]
        source: ScalarError,
    },
    #[error("the shader constant {name} is outside the range of a 32-bit unsigned integer")]
    ShaderCount {
        name: &'static str,
        #[source]
        source: TryFromIntError,
    },
    #[error("the {program:?} program does not parse as WGSL")]
    ParseProgram {
        program: ShaderProgram,
        #[source]
        source: Box<naga::front::wgsl::ParseError>,
    },
    #[error("the {program:?} program has no {entry_point} entry point for its target")]
    MissingEntryPoint {
        program: ShaderProgram,
        entry_point: String,
    },
    #[error(
        "the {entry_point} entry point of the {program:?} program fails validation for its target"
    )]
    ValidateEntryPoint {
        program: ShaderProgram,
        entry_point: String,
        #[source]
        source: Box<WithSpan<ValidationError>>,
    },
    #[error("cannot write the {entry_point} entry point of the {program:?} program as WGSL")]
    WriteWgsl {
        program: ShaderProgram,
        entry_point: String,
        #[source]
        source: naga::back::wgsl::Error,
    },
    #[error("cannot write the {entry_point} entry point of the {program:?} program as GLSL ES")]
    WriteGlslEs {
        program: ShaderProgram,
        entry_point: String,
        #[source]
        source: naga::back::glsl::Error,
    },
}
