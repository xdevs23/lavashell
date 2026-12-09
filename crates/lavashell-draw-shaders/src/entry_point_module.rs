// SPDX-License-Identifier: GPL-3.0-only
use crate::error::DrawShaderError;
use crate::programs::ShaderProgram;
use crate::target::ShaderTarget;
use naga::back::{glsl, wgsl};
use naga::compact::{KeepUnused, compact};
use naga::proc::BoundsCheckPolicies;
use naga::valid::{ModuleInfo, ValidationFlags, Validator};
use naga::{Module, ShaderStage};

// https://registry.khronos.org/webgl/specs/latest/2.0/#4.3
const WEBGL2_GLSL_ES_VERSION: u16 = 300;

pub struct EntryPointModule {
    program: ShaderProgram,
    entry_point: String,
    stage: ShaderStage,
    module: Module,
    info: ModuleInfo,
}

pub struct GlslEsSource {
    pub source: String,
    pub reflection: glsl::ReflectionInfo,
}

impl EntryPointModule {
    pub(crate) fn compile(
        program: ShaderProgram,
        target: ShaderTarget,
        module: &Module,
        entry_point: &str,
    ) -> Result<Self, DrawShaderError> {
        let missing = || DrawShaderError::MissingEntryPoint {
            program,
            entry_point: entry_point.to_owned(),
        };
        let mut module = module.clone();
        module
            .entry_points
            .retain(|entry| entry.name == entry_point);
        let stage = (module.entry_points.first())
            .map(|entry| entry.stage)
            .ok_or_else(missing)?;
        compact(&mut module, KeepUnused::No);
        let info = Validator::new(ValidationFlags::all(), target.capabilities())
            .validate(&module)
            .map_err(|source| DrawShaderError::ValidateEntryPoint {
                program,
                entry_point: entry_point.to_owned(),
                source: Box::new(source),
            })?;
        Ok(Self {
            program,
            entry_point: entry_point.to_owned(),
            stage,
            module,
            info,
        })
    }

    #[must_use]
    pub const fn module(&self) -> &Module {
        &self.module
    }

    #[must_use]
    pub const fn info(&self) -> &ModuleInfo {
        &self.info
    }

    #[must_use]
    pub const fn stage(&self) -> ShaderStage {
        self.stage
    }

    pub fn write_wgsl(&self) -> Result<String, DrawShaderError> {
        wgsl::write_string(&self.module, &self.info, wgsl::WriterFlags::empty()).map_err(|source| {
            DrawShaderError::WriteWgsl {
                program: self.program,
                entry_point: self.entry_point.clone(),
                source,
            }
        })
    }

    pub fn write_glsl_es(&self) -> Result<GlslEsSource, DrawShaderError> {
        let failed = |source| DrawShaderError::WriteGlslEs {
            program: self.program,
            entry_point: self.entry_point.clone(),
            source,
        };
        let options = glsl::Options {
            version: glsl::Version::Embedded {
                version: WEBGL2_GLSL_ES_VERSION,
                is_webgl: true,
            },
            writer_flags: glsl::WriterFlags::empty(),
            binding_map: glsl::BindingMap::default(),
            zero_initialize_workgroup_memory: true,
        };
        let pipeline = glsl::PipelineOptions {
            shader_stage: self.stage,
            entry_point: self.entry_point.clone(),
            multiview: None,
        };
        let mut source = String::new();
        let reflection = glsl::Writer::new(
            &mut source,
            &self.module,
            &self.info,
            &options,
            &pipeline,
            BoundsCheckPolicies::default(),
        )
        .and_then(|mut writer| writer.write())
        .map_err(failed)?;
        Ok(GlslEsSource { source, reflection })
    }
}
