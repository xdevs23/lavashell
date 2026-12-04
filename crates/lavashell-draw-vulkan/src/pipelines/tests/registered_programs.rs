// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::error::VulkanDrawError;
use crate::programs::ProgramBrushing;
use lavashell_draw::{
    Program, ProgramBodies, ProgramId, ReadsCoverage, ReadsLayer, WorkingPixel, register_program,
};
use lavashell_enum_values::FlagSet;
use lavashell_store::Store;
use lavashell_vulkan::{DescriptorKind, PipelineError, ShaderStage};

macro_rules! program_reading {
    ($name:ident, $reads:ty) => {
        struct $name;

        impl Program for $name {
            type Parameters = [f32; 4];
            type Element = ();
            type Reads = $reads;
        }
    };
}

program_reading!(Tint, ReadsCoverage);
program_reading!(Misspelled, ReadsCoverage);
program_reading!(LayerPeek, ReadsCoverage);
program_reading!(Wash, ReadsLayer);

const TINT: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(program_parameter(0u), local.x * 0.0, 0.0, 1.0);
}
";

const WASH: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return program_input() * program_parameter(0u);
}
";

const MISSPELLED: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return vec4<f32>(program_parametre(0u), 0.0, 0.0, 1.0);
}
";

const LAYER_PEEK: &str = "
fn run_program(local: vec2<f32>) -> vec4<f32> {
    return textureLoad(layer_image, vec2<i32>(local), 0);
}
";

fn register_coverage<P: Program<Parameters = [f32; 4], Element = (), Reads = ReadsCoverage>>(
    store: &mut Store,
    wgsl: &'static str,
) {
    register_program(
        store,
        ProgramBodies::<P> {
            wgsl,
            reference: |_parameters, _no_elements, _site| Ok(WorkingPixel::new([0.0; 4])?),
        },
    );
}

fn pipelines_for(
    register: impl FnOnce(&mut Store),
) -> Result<Result<Pipelines, VulkanDrawError>, DeviceTestFailure> {
    let mut store = Store::default();
    register(&mut store);
    let programs = ProgramLayer::registered_in(&store)?;
    let device = open_test_device_with(Features::new([DeviceFeature::DualSourceBlending]))?;
    let cache = PipelineCache::new(&device, None)?;
    Ok(Pipelines::new(&cache, &programs))
}

#[test]
fn new_pipelines_check_every_registered_program_without_building_a_pipeline_or_a_module()
-> Result<(), DeviceTestFailure> {
    let pipelines = pipelines_for(|store| {
        register_coverage::<Tint>(store, TINT);
        register_program(
            store,
            ProgramBodies::<Wash> {
                wgsl: WASH,
                reference: |_parameters, _no_elements, _site| Ok(WorkingPixel::new([0.0; 4])?),
            },
        );
    })??;
    assert!(pipelines.built.is_empty());
    assert!(pipelines.modules.is_empty());
    Ok(())
}

#[test]
fn a_registered_program_that_does_not_parse_fails_the_new_pipelines_with_its_parse_error()
-> Result<(), DeviceTestFailure> {
    let failed = pipelines_for(|store| {
        register_coverage::<Tint>(store, TINT);
        register_coverage::<Misspelled>(store, MISSPELLED);
    })?
    .err();
    assert!(
        matches!(
            failed,
            Some(VulkanDrawError::ParseProgram {
                program: ShaderProgram::Registered(program),
                ..
            }) if program == ProgramId::of::<Misspelled>()
        ),
        "{failed:?}"
    );
    Ok(())
}

#[test]
fn a_coverage_program_that_reads_the_layer_image_fails_the_new_pipelines_on_the_binding_it_lacks()
-> Result<(), DeviceTestFailure> {
    let failed = pipelines_for(|store| register_coverage::<LayerPeek>(store, LAYER_PEEK))?.err();
    assert!(
        matches!(
            failed,
            Some(VulkanDrawError::ProgramInterface {
                program: ShaderProgram::Registered(program),
                entry_point: "fs_covered_program",
                source: PipelineError::Binding {
                    stage: ShaderStage::Fragment,
                    set: 1,
                    binding: 0,
                    kind: DescriptorKind::SampledImage,
                },
            }) if program == ProgramId::of::<LayerPeek>()
        ),
        "{failed:?}"
    );
    Ok(())
}

#[test]
fn a_registered_program_builds_its_pipeline_from_the_words_checked_when_the_pipelines_started()
-> Result<(), DeviceTestFailure> {
    let mut pipelines = pipelines_for(|store| register_coverage::<Tint>(store, TINT))??;
    let key = PipelineKey::Program(ProgramId::of::<Tint>(), ProgramBrushing::Covered);
    pipelines.prepare([key])?;
    assert!(pipelines.pipeline(key).is_ok());
    assert_eq!(pipelines.modules.len(), 1);
    Ok(())
}
