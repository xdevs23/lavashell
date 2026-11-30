// SPDX-License-Identifier: GPL-3.0-only
use super::Pipelines;
use crate::blend_route::{BlendRoute, DualSourceBlending};
use crate::programs::{BlurStep, Brushing};
use crate::test_device::{DeviceTestFailure, open_test_device_with};
use lavashell_draw::{BlendMode, ProgramLayer};
use lavashell_vulkan::{DeviceFeature, Features, PipelineCache};
use std::collections::HashSet;

fn built_pipelines(features: Features) -> Result<Pipelines, DeviceTestFailure> {
    let device = open_test_device_with(features)?;
    Ok(Pipelines::new(
        &PipelineCache::new(&device, None)?,
        &ProgramLayer::default(),
    )?)
}

const COVERAGE_FOLDS_INTO_SOURCE: [BlendMode; 7] = [
    BlendMode::Dst,
    BlendMode::SrcOver,
    BlendMode::DstOver,
    BlendMode::DstOut,
    BlendMode::SrcAtop,
    BlendMode::Xor,
    BlendMode::Screen,
];

const DUAL_SOURCE: [BlendMode; 7] = [
    BlendMode::Clear,
    BlendMode::Src,
    BlendMode::SrcIn,
    BlendMode::DstIn,
    BlendMode::SrcOut,
    BlendMode::DstAtop,
    BlendMode::Modulate,
];

fn designed_route(mode: BlendMode, per_channel: bool, dual_source: bool) -> BlendRoute {
    let folds = COVERAGE_FOLDS_INTO_SOURCE.contains(&mode) && !per_channel;
    let subpixel_text = per_channel && mode == BlendMode::SrcOver;
    match (
        folds,
        DUAL_SOURCE.contains(&mode) || subpixel_text,
        dual_source,
    ) {
        (true, _, _) => BlendRoute::SingleSource(mode),
        (false, true, true) => BlendRoute::DualSource(mode),
        (false, true, false) | (false, false, _) => BlendRoute::DestinationRead,
    }
}

fn designed_draws(dual_source: bool) -> HashSet<(Brushing, BlendRoute)> {
    (Brushing::ALL.into_iter())
        .flat_map(|brushing| {
            let glyphs = matches!(brushing, Brushing::Glyph | Brushing::GlyphImage);
            [false, glyphs].into_iter().flat_map(move |per_channel| {
                (BlendMode::ALL.iter())
                    .map(move |&mode| (brushing, designed_route(mode, per_channel, dual_source)))
            })
        })
        .collect()
}

fn assert_only_the_strategy_of_the_device_is_built(pipelines: &Pipelines) {
    let built: HashSet<_> = pipelines.draws.keys().copied().collect();
    let designed = designed_draws(pipelines.dual_source == DualSourceBlending::Supported);
    assert_eq!(built, designed);
    let blurs: HashSet<_> = pipelines.blurs.keys().copied().collect();
    assert_eq!(blurs, BlurStep::ALL.into_iter().collect());
}

#[test]
fn a_device_with_dual_source_blending_gets_only_the_pipelines_of_its_routes()
-> Result<(), DeviceTestFailure> {
    let pipelines = built_pipelines(Features::new([DeviceFeature::DualSourceBlending]))?;
    assert_eq!(pipelines.dual_source, DualSourceBlending::Supported);
    assert_only_the_strategy_of_the_device_is_built(&pipelines);
    Ok(())
}

#[test]
fn a_device_without_dual_source_blending_gets_no_dual_source_pipeline()
-> Result<(), DeviceTestFailure> {
    let pipelines = built_pipelines(Features::default())?;
    assert_eq!(pipelines.dual_source, DualSourceBlending::Unsupported);
    assert_only_the_strategy_of_the_device_is_built(&pipelines);
    let dual_source_routes = (pipelines.draws.keys())
        .filter(|(_, route)| matches!(route, BlendRoute::DualSource(_)))
        .count();
    assert_eq!(dual_source_routes, 0);
    Ok(())
}
