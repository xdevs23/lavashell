// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

use lavashell_draw::{BlendMode, Program, ProgramId, ReadsCoverage};
use lavashell_draw_gpu::{GeometryRun, PassClear, PassStart, Shading, Step};
use lavashell_draw_shaders::{
    BlendRoute, Brushing, ExternalBrushing, ProgramBrushing, ShaderGroup,
};
use lavashell_test_draw_gpu::StandInSampling;
use lavashell_test_draw_gpu::steps::{
    backdrop, blended, composite, copy_of, fades, range, reading, sight,
};

type StandInStep = Step<StandInSampling>;

fn copy_passes(step: &StandInStep) -> usize {
    step.copy_passes()
}

fn geometry(start: Option<PassStart>, runs: Vec<GeometryRun<StandInSampling>>) -> StandInStep {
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
    assert_eq!(copy_passes(&copy_of()), 1);
    assert_eq!(copy_passes(&geometry(Some(cleared), Vec::new())), 0);
}

#[test]
fn every_draw_that_reads_the_destination_copies_it_once() {
    let runs = vec![
        GeometryRun::Draw(blended()),
        GeometryRun::Draw(reading()),
        GeometryRun::Draw(reading()),
    ];
    assert_eq!(copy_passes(&geometry(None, runs)), 2);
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
        copy_passes(&geometry(None, vec![unfaded.clone()])),
        1 + 1 + 1
    );
    assert_eq!(copy_passes(&geometry(None, vec![faded.clone()])), 2 + 1);
    assert_eq!(copy_passes(&geometry(None, vec![unfaded, faded])), 3 + 3);
}

#[test]
fn a_backdrop_copies_what_lies_below_each_fade_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(copy_passes(&backdrop(Vec::new(), blended())), 0);
    let read_through = fades([reading(), blended(), blended()]);
    assert_eq!(copy_passes(&backdrop(read_through, reading())), 3 + 1 + 1);
}

#[test]
fn a_filtered_composite_copies_the_layer_and_once_for_each_run_that_reads_the_destination() {
    assert_eq!(copy_passes(&composite(None, blended())), 0);
    assert_eq!(copy_passes(&composite(None, reading())), 1);
    assert_eq!(copy_passes(&composite(Some(blended()), blended())), 1);
    assert_eq!(
        copy_passes(&composite(Some(reading()), reading())),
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
    let external = Shading::External(ExternalBrushing::Image, StandInSampling::Decoded);
    assert!(!built(Brushing::Shape).samples_textures(blended));
    assert!(built(Brushing::Shape).samples_textures(reading));
    assert!(!program(ProgramBrushing::Covered).samples_textures(reading));
    for shading in [
        built(Brushing::Layer),
        built(Brushing::Glyph),
        built(Brushing::Image),
        built(Brushing::GlyphImage),
        built(Brushing::Ramp),
        built(Brushing::GlyphRamp),
        program(ProgramBrushing::Shape),
        program(ProgramBrushing::GlyphMask),
        external,
    ] {
        assert!(shading.samples_textures(blended), "{shading:?}");
    }
}

#[test]
fn layers_are_sampled_by_built_layer_draws_and_by_programs_over_an_image() {
    let built = |brushing| Shading::<StandInSampling>::Built(brushing, ShaderGroup::full());
    let program =
        |brushing| Shading::<StandInSampling>::Program(ProgramId::of::<Sheen>(), brushing);
    assert!(built(Brushing::Layer).samples_a_layer());
    assert!(program(ProgramBrushing::Shape).samples_a_layer());
    assert!(program(ProgramBrushing::GlyphMask).samples_a_layer());
    assert!(!program(ProgramBrushing::Covered).samples_a_layer());
    assert!(!built(Brushing::Glyph).samples_a_layer());
    assert!(
        !Shading::External(ExternalBrushing::GlyphImage, StandInSampling::Decoded)
            .samples_a_layer()
    );
}
