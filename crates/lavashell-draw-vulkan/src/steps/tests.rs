// SPDX-License-Identifier: GPL-3.0-only
use super::fixtures::{backdrop, blended, composite, copy_of, fades, range, reading, sight};
use super::{GeometryRun, PassClear, PassStart, Shading, Step};
use crate::blend_route::BlendRoute;
use crate::programs::{Brushing, ExternalBrushing, ProgramBrushing};
use crate::shader_groups::ShaderGroup;
use lavashell_draw::{BlendMode, Program, ProgramId, ReadsCoverage};
use lavashell_vulkan::ExternalSampling;

fn geometry(start: Option<PassStart>, runs: Vec<GeometryRun>) -> Step {
    Step::Geometry {
        target: 0,
        start,
        runs,
    }
}

#[test]
fn a_pass_that_starts_from_the_target_below_copies_once_and_a_cleared_pass_copies_nothing() {
    let cleared = PassStart::Clear(PassClear {
        color: [0.0; 4],
        range: range(),
    });
    assert_eq!(copy_of().copy_passes(), 1);
    assert_eq!(geometry(Some(cleared), Vec::new()).copy_passes(), 0);
}

#[test]
fn every_draw_that_reads_the_destination_copies_it_once() {
    let runs = vec![
        GeometryRun::Draw(blended()),
        GeometryRun::Draw(reading()),
        GeometryRun::Draw(reading()),
    ];
    assert_eq!(geometry(None, runs).copy_passes(), 2);
}

#[test]
fn a_program_copies_what_lies_below_each_fade_and_once_for_each_run_that_reads_the_destination() {
    let unfaded = GeometryRun::Program {
        sight: sight(Vec::new(), Some(reading())),
        runs: vec![reading(), blended()],
    };
    let faded = GeometryRun::Program {
        sight: sight(fades([reading(), blended()]), None),
        runs: Vec::new(),
    };
    assert_eq!(
        geometry(None, vec![unfaded.clone()]).copy_passes(),
        1 + 1 + 1
    );
    assert_eq!(geometry(None, vec![faded.clone()]).copy_passes(), 2 + 1);
    assert_eq!(geometry(None, vec![unfaded, faded]).copy_passes(), 3 + 3);
}

#[test]
fn a_backdrop_copies_what_lies_below_each_fade_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(backdrop(Vec::new(), blended()).copy_passes(), 1);
    let read_through = fades([reading(), blended(), blended()]);
    assert_eq!(backdrop(read_through, reading()).copy_passes(), 3 + 1 + 1);
}

#[test]
fn a_filtered_composite_copies_the_layer_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(composite(None, blended()).copy_passes(), 0);
    assert_eq!(composite(None, reading()).copy_passes(), 1);
    assert_eq!(composite(Some(blended()), blended()).copy_passes(), 1);
    assert_eq!(
        composite(Some(reading()), reading()).copy_passes(),
        1 + 1 + 1
    );
}

struct Sheen;

impl Program for Sheen {
    type Parameters = [f32; 4];
    type Element = ();
    type Reads = ReadsCoverage;
}

#[test]
fn only_a_shape_reading_no_destination_and_a_covering_program_sample_no_texture() {
    let blended = BlendRoute::SingleSource(BlendMode::SrcOver);
    let reading = BlendRoute::DestinationRead;
    let built = |brushing| Shading::Built(brushing, ShaderGroup::full());
    let program = |brushing| Shading::Program(ProgramId::of::<Sheen>(), brushing);
    let external = Shading::External(ExternalBrushing::Image, ExternalSampling::Rgba);
    assert!(!built(Brushing::Shape).samples_textures(blended));
    assert!(built(Brushing::Shape).samples_textures(reading));
    assert!(!program(ProgramBrushing::Covered).samples_textures(reading));
    for shading in [
        built(Brushing::Layer),
        built(Brushing::Glyph),
        built(Brushing::Image),
        built(Brushing::GlyphImage),
        program(ProgramBrushing::Shape),
        program(ProgramBrushing::GlyphMask),
        external,
    ] {
        assert!(shading.samples_textures(blended), "{shading:?}");
    }
}

#[test]
fn layers_are_sampled_by_built_layer_draws_and_by_programs_over_an_image() {
    let built = |brushing| Shading::Built(brushing, ShaderGroup::full());
    let program = |brushing| Shading::Program(ProgramId::of::<Sheen>(), brushing);
    assert!(built(Brushing::Layer).samples_a_layer());
    assert!(program(ProgramBrushing::Shape).samples_a_layer());
    assert!(program(ProgramBrushing::GlyphMask).samples_a_layer());
    assert!(!program(ProgramBrushing::Covered).samples_a_layer());
    assert!(!built(Brushing::Glyph).samples_a_layer());
    assert!(
        !Shading::External(ExternalBrushing::GlyphImage, ExternalSampling::Rgba).samples_a_layer()
    );
}
