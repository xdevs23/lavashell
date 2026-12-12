// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    BlendRoute, Brushing, DrawShaderError, DualSource, ExternalBrushing, MenuGroup, Program,
    ProgramBrushing, ShaderResource, ShaderTarget, VS_INDEXED_ENTRY, draw_source,
};
use lavashell_draw::{BlendMode, Program as DrawProgram, ProgramId, ProgramInput, ReadsCoverage};
use naga::{Binding, Module, TypeInner};

struct TestProgram;

impl DrawProgram for TestProgram {
    type Parameters = ();
    type Element = ();
    type Reads = ReadsCoverage;
}

fn scalar_count(module: &Module, ty: naga::Handle<naga::Type>) -> u32 {
    match module.types[ty].inner {
        TypeInner::Scalar(_) => 1,
        TypeInner::Vector { size, .. } => match size {
            naga::VectorSize::Bi => 2,
            naga::VectorSize::Tri => 3,
            naga::VectorSize::Quad => 4,
        },
        _ => 0,
    }
}

fn struct_locations(module: &Module, ty: naga::Handle<naga::Type>) -> Vec<(u32, u32)> {
    let TypeInner::Struct { ref members, .. } = module.types[ty].inner else {
        return Vec::new();
    };
    let mut locations: Vec<(u32, u32)> = members
        .iter()
        .filter_map(|member| match member.binding {
            Some(Binding::Location { location, .. }) => {
                Some((location, scalar_count(module, member.ty)))
            }
            _ => None,
        })
        .collect();
    locations.sort_by_key(|&(location, _)| location);
    locations
}

fn vertex_output_locations(
    program: &Program,
    entry: &str,
) -> Result<Vec<(u32, u32)>, DrawShaderError> {
    let compiled = program.entry_point(entry)?;
    let module = compiled.module();
    let result = module.entry_points[0].function.result.as_ref();
    Ok(result.map_or_else(Vec::new, |res| struct_locations(module, res.ty)))
}

fn fragment_input_locations(
    program: &Program,
    entry: &str,
) -> Result<Vec<(u32, u32)>, DrawShaderError> {
    let compiled = program.entry_point(entry)?;
    let module = compiled.module();
    let argument = module.entry_points[0].function.arguments.first();
    Ok(argument.map_or_else(Vec::new, |arg| struct_locations(module, arg.ty)))
}

#[test]
fn every_draw_brushing_matches_its_vertex_and_fragment_varying_interface_and_stays_lean()
-> Result<(), DrawShaderError> {
    let route = BlendRoute::SingleSource(BlendMode::SrcOver);
    for menu in MenuGroup::ALL {
        let program = Program::parse_draw(menu.group(), ShaderTarget::VULKAN)?;
        for brushing in Brushing::ALL {
            let vs = vertex_output_locations(&program, brushing.vertex_entry())?;
            let fs = fragment_input_locations(&program, brushing.fragment_entry(route))?;
            assert_eq!(vs, fs, "{menu:?} {brushing:?}");
        }
    }

    let rects = Program::parse_draw(MenuGroup::Rects.group(), ShaderTarget::VULKAN)?;
    let expected_rects = [
        (Brushing::Shape, 1usize, 4u32),
        (Brushing::Glyph, 4, 14),
        (Brushing::Layer, 2, 8),
        (Brushing::Ramp, 3, 8),
        (Brushing::GlyphRamp, 6, 18),
        (Brushing::Image, 3, 10),
        (Brushing::GlyphImage, 3, 10),
    ];
    for (brushing, expected_slots, expected_scalars) in expected_rects {
        let locs = fragment_input_locations(&rects, brushing.fragment_entry(route))?;
        let scalars: u32 = locs.iter().map(|&(_, count)| count).sum();
        assert_eq!(locs.len(), expected_slots, "{brushing:?} slots");
        assert_eq!(scalars, expected_scalars, "{brushing:?} scalars");
    }

    let partial_rects = Program::parse_draw(MenuGroup::PartialRects.group(), ShaderTarget::VULKAN)?;
    let expected_partial = [
        (Brushing::Shape, 4usize, 16u32),
        (Brushing::Glyph, 6, 22),
        (Brushing::Layer, 5, 18),
        (Brushing::Ramp, 6, 20),
        (Brushing::GlyphRamp, 8, 26),
        (Brushing::Image, 4, 14),
        (Brushing::GlyphImage, 4, 14),
    ];
    for (brushing, expected_slots, expected_scalars) in expected_partial {
        let locs = fragment_input_locations(&partial_rects, brushing.fragment_entry(route))?;
        let scalars: u32 = locs.iter().map(|&(_, count)| count).sum();
        assert_eq!(locs.len(), expected_slots, "partial {brushing:?} slots");
        assert_eq!(scalars, expected_scalars, "partial {brushing:?} scalars");
    }

    let rect_gradients =
        Program::parse_draw(MenuGroup::RectGradients.group(), ShaderTarget::VULKAN)?;
    let grad_locs =
        fragment_input_locations(&rect_gradients, Brushing::Shape.fragment_entry(route))?;
    assert_eq!(grad_locs.len(), 6);
    assert_eq!(grad_locs.iter().map(|&(_, c)| c).sum::<u32>(), 20);

    let full = Program::parse_draw(MenuGroup::Full.group(), ShaderTarget::VULKAN)?;
    let full_shape_locs = fragment_input_locations(&full, Brushing::Shape.fragment_entry(route))?;
    assert_eq!(full_shape_locs.len(), 8);
    assert_eq!(full_shape_locs.iter().map(|&(_, c)| c).sum::<u32>(), 28);
    Ok(())
}

#[test]
fn webgpu_webgl2_external_and_registered_programs_match_lean_varying_interfaces()
-> Result<(), DrawShaderError> {
    let route = BlendRoute::SingleSource(BlendMode::SrcOver);
    let targets = [
        ShaderTarget::webgpu(DualSource::Supported),
        ShaderTarget::webgpu(DualSource::Unsupported),
        ShaderTarget::webgl2(
            ShaderResource::UniformConstants.binding(),
            DualSource::Unsupported,
        ),
    ];
    for target in targets {
        for menu in [
            MenuGroup::Rects,
            MenuGroup::PartialRects,
            MenuGroup::AxisRounded,
            MenuGroup::RectGradients,
            MenuGroup::Full,
        ] {
            let program = Program::parse_draw(menu.group(), target)?;
            for brushing in Brushing::ALL {
                let vs = vertex_output_locations(&program, brushing.vertex_entry())?;
                let fs = fragment_input_locations(&program, brushing.fragment_entry(route))?;
                assert_eq!(vs, fs, "{target:?} {menu:?} {brushing:?}");
            }
        }
    }

    let external = Program::parse_external(ShaderTarget::VULKAN)?;
    let external_vs = vertex_output_locations(&external, VS_INDEXED_ENTRY)?;
    assert_eq!(external_vs.len(), 6);
    assert_eq!(external_vs.iter().map(|&(_, c)| c).sum::<u32>(), 22);
    for brushing in ExternalBrushing::ALL {
        let fs = fragment_input_locations(&external, brushing.fragment_entry(route))?;
        assert_eq!(external_vs, fs, "external {brushing:?}");
    }

    let covered_body =
        "fn run_program(at: vec2<f32>) -> vec4<f32> { return vec4<f32>(at, 0.0, 1.0); }";
    let image_body = "fn run_program(at: vec2<f32>) -> vec4<f32> { return program_input() + vec4<f32>(at, 0.0, 0.0); }";
    let registered_cases = [
        (ProgramInput::Absent, covered_body),
        (ProgramInput::Image, image_body),
    ];
    for (input, body) in registered_cases {
        let program = Program::parse_registered(
            ProgramId::of::<TestProgram>(),
            body,
            input,
            ShaderTarget::VULKAN,
        )?;
        let vs = vertex_output_locations(&program, VS_INDEXED_ENTRY)?;
        assert_eq!(vs.len(), 6);
        assert_eq!(vs.iter().map(|&(_, c)| c).sum::<u32>(), 22);
        for &brushing in ProgramBrushing::of_input(input) {
            let fs = fragment_input_locations(
                &program,
                brushing.fragment_entry(brushing.route(DualSource::Supported)),
            )?;
            assert_eq!(vs, fs, "registered {input:?} {brushing:?}");
        }
    }
    Ok(())
}

#[test]
fn non_axis_rounded_groups_omit_axis_rrect_wgsl_and_axis_rounded_keeps_lean_varyings()
-> Result<(), DrawShaderError> {
    let omitted = [
        "axis_rrect_area",
        "axis_corner_cut",
        "axis_shape_area",
        "SHAPE_AXIS_ROUNDED_RECT",
        "SHAPE_AXIS_BAND",
        "SHAPE_AXIS_CUTOUT",
    ];
    for menu in [
        MenuGroup::Rects,
        MenuGroup::PartialRects,
        MenuGroup::PureShadows,
        MenuGroup::RectGradients,
    ] {
        let source = draw_source(menu.group());
        for symbol in omitted {
            assert!(!source.contains(symbol), "{menu:?} contained {symbol}");
        }
    }
    let full_cover_source = draw_source(MenuGroup::Rects.group());
    assert!(!full_cover_source.contains("pixel_coverage"));
    assert!(!full_cover_source.contains("CoverageInput"));
    assert!(!full_cover_source.contains("box_clip_bounds"));
    let full_cover_program = Program::parse_draw(MenuGroup::Rects.group(), ShaderTarget::VULKAN)?;
    let route = BlendRoute::SingleSource(BlendMode::SrcOver);
    for brushing in [
        Brushing::Shape,
        Brushing::Ramp,
        Brushing::Glyph,
        Brushing::GlyphRamp,
        Brushing::Layer,
    ] {
        let fs = full_cover_program.entry_point(brushing.fragment_entry(route))?;
        let fs_names: Vec<_> = fs
            .module()
            .functions
            .iter()
            .filter_map(|(_handle, function)| function.name.as_deref())
            .collect();
        assert!(
            !fs_names.contains(&"frame_word"),
            "full cover {brushing:?} read storage buffer: {fs_names:?}"
        );
        assert!(
            !fs_names.contains(&"pixel_coverage"),
            "full cover {brushing:?} kept pixel_coverage: {fs_names:?}"
        );
    }
    let axis_source = draw_source(MenuGroup::AxisRounded.group());
    assert!(axis_source.contains("axis_rrect_area"));
    assert!(axis_source.contains("axis_corner_cut"));
    assert!(!axis_source.contains("sweep_covered_area"));

    let route = BlendRoute::SingleSource(BlendMode::SrcOver);
    let axis_program = Program::parse_draw(MenuGroup::AxisRounded.group(), ShaderTarget::VULKAN)?;
    let locs = fragment_input_locations(&axis_program, Brushing::Shape.fragment_entry(route))?;
    assert_eq!(locs.len(), 4);
    assert_eq!(locs.iter().map(|&(_, count)| count).sum::<u32>(), 16);

    for brushing in [Brushing::Glyph, Brushing::GlyphRamp] {
        let fs = axis_program.entry_point(brushing.fragment_entry(route))?;
        let fs_names: Vec<_> = fs
            .module()
            .functions
            .iter()
            .filter_map(|(_handle, function)| function.name.as_deref())
            .collect();
        assert!(!fs_names.contains(&"mask_bilinear"), "{brushing:?}");
        assert!(!fs_names.contains(&"mask_affine_bilinear"), "{brushing:?}");
        assert!(
            fs_names.contains(&"mask_coverage_interpolated"),
            "{brushing:?}"
        );
        let vs = axis_program.entry_point(brushing.vertex_entry())?;
        let vs_names: Vec<_> = vs
            .module()
            .functions
            .iter()
            .filter_map(|(_handle, function)| function.name.as_deref())
            .collect();
        assert!(vs_names.contains(&"mask_vertex"), "{brushing:?}");
    }
    Ok(())
}
