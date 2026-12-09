// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::BlendMode;
use lavashell_draw_shaders::{
    BlendRoute, Brushing, DrawShaderError, DualSource, EntryPointModule, ExternalBrushing, Program,
    ProgramBrushing, ShaderGroup, ShaderTarget,
};
use lavashell_test_draw_programs::{ProgramsFailure, every_program};
use naga::valid::{Capabilities, ShaderStages, ValidationError, ValidationFlags, Validator};
use naga::{
    AddressSpace, Binding, Expression, Literal, Module, ResourceBinding, TypeInner, WithSpan,
};
use std::collections::BTreeSet;

const CONSTANTS_SLOT: ResourceBinding = ResourceBinding {
    group: 2,
    binding: 0,
};

#[derive(Debug, thiserror::Error)]
enum TargetFailure {
    #[error(transparent)]
    Programs(#[from] ProgramsFailure),
    #[error(transparent)]
    Shader(#[from] DrawShaderError),
    #[error("naga cannot parse the WGSL written for {entry_point}")]
    ParseWrittenWgsl {
        entry_point: String,
        #[source]
        source: Box<naga::front::wgsl::ParseError>,
    },
    #[error("naga refuses the WGSL written for {entry_point}")]
    ValidateWrittenWgsl {
        entry_point: String,
        #[source]
        source: Box<WithSpan<ValidationError>>,
    },
}

fn webgpu_targets() -> [ShaderTarget; 2] {
    DualSource::ALL.map(|dual_source| ShaderTarget::webgpu(CONSTANTS_SLOT, dual_source))
}

fn webgl2_targets() -> [ShaderTarget; 2] {
    DualSource::ALL.map(|dual_source| ShaderTarget::webgl2(CONSTANTS_SLOT, dual_source))
}

fn every_target() -> impl Iterator<Item = ShaderTarget> {
    [ShaderTarget::VULKAN]
        .into_iter()
        .chain(webgpu_targets())
        .chain(webgl2_targets())
}

fn compile_every_entry_point(
    target: ShaderTarget,
) -> Result<Vec<(String, EntryPointModule)>, TargetFailure> {
    let mut compiled = Vec::new();
    for program in every_program(target)? {
        for entry in &program.module().entry_points {
            compiled.push((entry.name.clone(), program.entry_point(&entry.name)?));
        }
    }
    Ok(compiled)
}

fn holds_a_second_source(module: &Module) -> bool {
    (module.types.iter()).any(|(_, ty)| match &ty.inner {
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
    })
}

fn address_spaces(module: &Module) -> Vec<AddressSpace> {
    (module.global_variables.iter())
        .map(|(_, variable)| variable.space)
        .collect()
}

fn dual_source_entries() -> BTreeSet<&'static str> {
    let route = BlendRoute::DualSource(BlendMode::Src);
    let single = BlendRoute::SingleSource(BlendMode::Src);
    (Brushing::ALL
        .map(|brushing| brushing.fragment_entry(route))
        .into_iter())
    .chain(ExternalBrushing::ALL.map(|brushing| brushing.fragment_entry(route)))
    .chain(
        (ProgramBrushing::ALL.into_iter())
            .map(|brushing| {
                (
                    brushing.fragment_entry(route),
                    brushing.fragment_entry(single),
                )
            })
            .filter(|(dual, single)| dual != single)
            .map(|(dual, _)| dual),
    )
    .collect()
}

fn entry_names(program: &Program) -> BTreeSet<String> {
    (program.module().entry_points.iter())
        .map(|entry| entry.name.clone())
        .collect()
}

#[test]
fn only_vulkan_validates_with_push_constants_and_only_supported_dual_source_with_its_blending() {
    assert!(
        ShaderTarget::VULKAN
            .capabilities()
            .contains(Capabilities::PUSH_CONSTANT)
    );
    for target in webgpu_targets().into_iter().chain(webgl2_targets()) {
        assert!(!target.capabilities().contains(Capabilities::PUSH_CONSTANT));
        assert_eq!(
            target
                .capabilities()
                .contains(Capabilities::DUAL_SOURCE_BLENDING),
            target.dual_source == DualSource::Supported
        );
    }
}

#[test]
fn every_entry_point_of_every_program_validates_with_only_the_capabilities_of_each_target()
-> Result<(), TargetFailure> {
    for target in every_target() {
        for (entry_point, compiled) in compile_every_entry_point(target)? {
            let module = compiled.module();
            assert_eq!(module.entry_points.len(), 1, "{entry_point}");
            if target.dual_source == DualSource::Unsupported {
                assert!(!holds_a_second_source(module), "{entry_point}");
            }
            if target.constants != ShaderTarget::VULKAN.constants {
                assert!(
                    !address_spaces(module).contains(&AddressSpace::PushConstant),
                    "{entry_point}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_target_without_dual_source_blending_drops_exactly_the_dual_source_entry_points()
-> Result<(), TargetFailure> {
    let dual = dual_source_entries();
    for (supported, unsupported) in [
        (webgpu_targets()[0], webgpu_targets()[1]),
        (webgl2_targets()[0], webgl2_targets()[1]),
    ] {
        let kept = every_program(supported)?;
        let dropped = every_program(unsupported)?;
        assert_eq!(kept.len(), dropped.len());
        for (with, without) in kept.iter().zip(&dropped) {
            let removed: BTreeSet<String> =
                (entry_names(with).difference(&entry_names(without)).cloned()).collect();
            let dual_in_program: BTreeSet<String> = (entry_names(with).into_iter())
                .filter(|name| dual.contains(name.as_str()))
                .collect();
            assert_eq!(removed, dual_in_program, "{:?}", with.id());
            assert!(
                !holds_a_second_source(without.module()),
                "{:?}",
                without.id()
            );
        }
    }
    Ok(())
}

#[test]
fn webgpu_wgsl_parses_and_validates_again_without_push_constants_or_unsupported_dual_source()
-> Result<(), TargetFailure> {
    for target in webgpu_targets() {
        for (entry_point, compiled) in compile_every_entry_point(target)? {
            let wgsl = compiled.write_wgsl()?;
            let enables_dual_source =
                (wgsl.lines()).any(|line| line.trim() == "enable dual_source_blending;");
            if target.dual_source == DualSource::Unsupported {
                assert!(!enables_dual_source, "{entry_point}");
            }
            assert!(!wgsl.contains("var<push_constant>"), "{entry_point}");
            let written = naga::front::wgsl::parse_str(&wgsl).map_err(|source| {
                TargetFailure::ParseWrittenWgsl {
                    entry_point: entry_point.clone(),
                    source: Box::new(source),
                }
            })?;
            assert!(!address_spaces(&written).contains(&AddressSpace::PushConstant));
            assert_eq!(holds_a_second_source(&written), enables_dual_source);
            let validated =
                Validator::new(ValidationFlags::all(), target.capabilities()).validate(&written);
            let info = validated.map_err(|source| TargetFailure::ValidateWrittenWgsl {
                entry_point: entry_point.clone(),
                source: Box::new(source),
            })?;
            let available = info.get_entry_point(0).available_stages;
            assert!(
                stages_of(compiled.stage()).is_some_and(|stages| available.contains(stages)),
                "{entry_point}"
            );
        }
    }
    Ok(())
}

const fn stages_of(stage: naga::ShaderStage) -> Option<ShaderStages> {
    match stage {
        naga::ShaderStage::Vertex => Some(ShaderStages::VERTEX),
        naga::ShaderStage::Fragment => Some(ShaderStages::FRAGMENT),
        naga::ShaderStage::Compute => Some(ShaderStages::COMPUTE),
        naga::ShaderStage::Task | naga::ShaderStage::Mesh => None,
    }
}

fn declares_buffer_blocks(glsl: &str) -> bool {
    glsl.split(|character: char| !character.is_alphanumeric() && character != '_')
        .any(|word| word == "buffer")
}

#[test]
fn webgl2_glsl_es_starts_at_version_300_es_and_reads_no_storage_buffers()
-> Result<(), TargetFailure> {
    for target in webgl2_targets() {
        for (entry_point, compiled) in compile_every_entry_point(target)? {
            assert!(
                !(address_spaces(compiled.module()).iter())
                    .any(|space| matches!(space, AddressSpace::Storage { .. })),
                "{entry_point}"
            );
            let glsl = compiled.write_glsl_es()?;
            assert!(glsl.source.starts_with("#version 300 es"), "{entry_point}");
            assert!(!declares_buffer_blocks(&glsl.source), "{entry_point}");
        }
    }
    Ok(())
}

fn f32_constant(module: &Module, name: &str) -> Option<f32> {
    (module.constants.iter())
        .filter(|(_, constant)| constant.name.as_deref() == Some(name))
        .find_map(
            |(_, constant)| match module.global_expressions[constant.init] {
                Expression::Literal(Literal::F32(value)) => Some(value),
                _ => None,
            },
        )
}

#[test]
fn row_zero_lies_at_clip_y_plus_one_only_for_webgpu() -> Result<(), DrawShaderError> {
    for target in every_target() {
        let program = Program::parse_draw(ShaderGroup::full(), target)?;
        let expected = if webgpu_targets().contains(&target) {
            1.0
        } else {
            -1.0
        };
        assert_eq!(
            f32_constant(program.module(), "CLIP_Y_OF_ROW_ZERO"),
            Some(expected)
        );
    }
    Ok(())
}
