// SPDX-License-Identifier: GPL-3.0-only
use super::{
    BlurJob, DrawRun, FadeBelow, GeometryRun, ImageTexture, PassStart, ProgramSight, Shading,
    SightBlur, Step,
};
use crate::blend_route::BlendRoute;
use crate::glyph_pages::AtlasPage;
use crate::programs::Brushing;
use crate::shader_groups::ShaderGroup;
use lavashell_draw::{BlendMode, BlurEdgeMode, PixelRange};

pub(crate) fn range() -> PixelRange {
    PixelRange {
        columns: 13..58,
        rows: 9..41,
    }
}

fn layer_run(route: BlendRoute, reads: Option<PixelRange>) -> DrawRun {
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

pub(crate) fn sampling(
    shading: Shading,
    mask: Option<AtlasPage>,
    image: Option<ImageTexture>,
) -> DrawRun {
    DrawRun {
        shading,
        mask,
        image,
        ..blended()
    }
}

pub(crate) fn reading_its_destination(run: DrawRun) -> DrawRun {
    DrawRun {
        route: BlendRoute::DestinationRead,
        reads: Some(range()),
        ..run
    }
}

pub(crate) fn blended() -> DrawRun {
    layer_run(BlendRoute::SingleSource(BlendMode::SrcOver), None)
}

pub(crate) fn reading() -> DrawRun {
    layer_run(BlendRoute::DestinationRead, Some(range()))
}

fn blur_job() -> BlurJob {
    BlurJob {
        read: range(),
        levels: 0,
        edge: BlurEdgeMode::Clamp,
        radius: 1,
        kernel_at: 0,
    }
}

pub(crate) fn fades(mixes: impl IntoIterator<Item = DrawRun>) -> Vec<FadeBelow> {
    (1..)
        .zip(mixes)
        .map(|(below, mix)| FadeBelow { below, mix })
        .collect()
}

pub(crate) fn sight(fades: Vec<FadeBelow>, blurred_over: Option<DrawRun>) -> ProgramSight {
    ProgramSight {
        fades,
        read: range(),
        blur: blurred_over.map(|blurred_over| SightBlur {
            job: blur_job(),
            blurred_over,
        }),
    }
}

pub(crate) fn geometry(runs: impl IntoIterator<Item = GeometryRun>) -> Step {
    Step::Geometry {
        target: 0,
        start: None,
        runs: runs.into_iter().collect(),
    }
}

pub(crate) fn copy_of() -> Step {
    Step::Geometry {
        target: 1,
        start: Some(PassStart::CopyOf {
            source: 0,
            range: range(),
        }),
        runs: Vec::new(),
    }
}

pub(crate) fn backdrop(fades: Vec<FadeBelow>, run: DrawRun) -> Step {
    Step::Backdrop {
        target: 0,
        written: range(),
        fades,
        blur: blur_job(),
        run,
    }
}

pub(crate) fn composite(filter: Option<DrawRun>, run: DrawRun) -> Step {
    Step::Composite {
        source: 1,
        destination: 0,
        bounds: range(),
        filter,
        blur: None,
        run,
    }
}
