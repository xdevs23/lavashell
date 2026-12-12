// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{BlendMode, BlurEdgeMode, PixelRange};
use lavashell_draw_gpu::{
    AtlasPage, BackdropBatch, BackdropDraw, BlurJob, DrawRun, FadeBelow, GeometryRun, ImageTexture,
    PassStart, ProgramSight, Shading, SightBlur, Step,
};
use lavashell_draw_shaders::{BlendRoute, Brushing, ShaderGroup};

#[must_use]
pub fn range() -> PixelRange {
    PixelRange {
        columns: 13..58,
        rows: 9..41,
    }
}

fn layer_run<Sampling>(route: BlendRoute, reads: Option<PixelRange>) -> DrawRun<Sampling> {
    DrawRun {
        shading: Shading::Built(Brushing::Layer, ShaderGroup::full()),
        mode: BlendMode::SrcOver,
        route,
        instances: 0..1,
        reads,
        scissor: range(),
        mask: None,
        image: None,
    }
}

#[must_use]
pub fn sampling<Sampling>(
    shading: Shading<Sampling>,
    mask: Option<AtlasPage>,
    image: Option<ImageTexture<Sampling>>,
) -> DrawRun<Sampling> {
    DrawRun {
        shading,
        mask,
        image,
        ..blended()
    }
}

#[must_use]
pub fn reading_its_destination<Sampling>(run: DrawRun<Sampling>) -> DrawRun<Sampling> {
    DrawRun {
        route: BlendRoute::DestinationRead,
        reads: Some(range()),
        ..run
    }
}

#[must_use]
pub fn blended<Sampling>() -> DrawRun<Sampling> {
    layer_run(BlendRoute::SingleSource(BlendMode::SrcOver), None)
}

#[must_use]
pub fn reading<Sampling>() -> DrawRun<Sampling> {
    layer_run(BlendRoute::DestinationRead, Some(range()))
}

fn blur_job() -> BlurJob {
    BlurJob {
        read: range(),
        written: range(),
        four_x_levels: 0,
        two_x_levels: 0,
        edge: BlurEdgeMode::Clamp,
        radius: 1,
        kernel_at: 0,
    }
}

#[must_use]
pub fn fades<Sampling>(
    mixes: impl IntoIterator<Item = DrawRun<Sampling>>,
) -> Vec<FadeBelow<Sampling>> {
    (1..)
        .zip(mixes)
        .map(|(below, mix)| FadeBelow { below, mix })
        .collect()
}

#[must_use]
pub fn sight<Sampling>(
    fades: Vec<FadeBelow<Sampling>>,
    blurred_over: Option<DrawRun<Sampling>>,
) -> ProgramSight<Sampling> {
    ProgramSight {
        fades,
        read: range(),
        blur: blurred_over.map(|blurred_over| SightBlur {
            job: blur_job(),
            blurred_over,
        }),
    }
}

#[must_use]
pub fn geometry<Sampling>(runs: impl IntoIterator<Item = GeometryRun<Sampling>>) -> Step<Sampling> {
    Step::Geometry {
        target: 0,
        start: None,
        runs: runs.into_iter().collect(),
    }
}

#[must_use]
pub fn copy_of<Sampling>() -> Step<Sampling> {
    Step::Geometry {
        target: 1,
        start: Some(PassStart::CopyOf {
            source: 0,
            range: range(),
        }),
        runs: Vec::new(),
    }
}

#[must_use]
pub fn backdrop<Sampling>(
    fades: Vec<FadeBelow<Sampling>>,
    run: DrawRun<Sampling>,
) -> Step<Sampling> {
    Step::Backdrop {
        target: 0,
        fades,
        blurs: BackdropBatch::one(BackdropDraw {
            written: range(),
            blur: blur_job(),
            runs: vec![run],
        }),
        following: Vec::new(),
    }
}

#[must_use]
pub fn composite<Sampling>(
    filter: Option<DrawRun<Sampling>>,
    run: DrawRun<Sampling>,
) -> Step<Sampling> {
    Step::Composite {
        source: 1,
        destination: 0,
        bounds: range(),
        filter,
        blur: None,
        run,
    }
}
