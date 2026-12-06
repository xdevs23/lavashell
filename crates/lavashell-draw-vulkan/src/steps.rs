// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::glyph_pages::AtlasPage;
use crate::programs::{BlurStep, Brushing, ExternalBrushing, ProgramBrushing};
use crate::shader_groups::ShaderGroup;
use crate::uploaded_images::ImageKey;
use lavashell_draw::{BlendMode, BlurEdgeMode, ExternalImageId, PixelRange, ProgramId};
use lavashell_vulkan::ExternalSampling;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Shading {
    Built(Brushing, ShaderGroup),
    Program(ProgramId, ProgramBrushing),
    External(ExternalBrushing, ExternalSampling),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ImageTexture {
    Uploaded(ImageKey),
    External {
        image: ExternalImageId,
        sampling: ExternalSampling,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DrawRun {
    pub(crate) shading: Shading,
    pub(crate) mode: BlendMode,
    pub(crate) route: BlendRoute,
    pub(crate) instances: Range<u32>,
    pub(crate) reads: Option<PixelRange>,
    pub(crate) scissor: PixelRange,
    pub(crate) mask: Option<AtlasPage>,
    pub(crate) image: Option<ImageTexture>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BlurJob {
    pub(crate) read: PixelRange,
    pub(crate) levels: usize,
    pub(crate) edge: BlurEdgeMode,
    pub(crate) radius: u32,
    pub(crate) kernel_at: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PassClear {
    pub(crate) color: [f32; 4],
    pub(crate) range: PixelRange,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FadeBelow {
    pub(crate) below: usize,
    pub(crate) mix: DrawRun,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SightBlur {
    pub(crate) job: BlurJob,
    pub(crate) blurred_over: DrawRun,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProgramSight {
    pub(crate) fades: Vec<FadeBelow>,
    pub(crate) read: PixelRange,
    pub(crate) blur: Option<SightBlur>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum GeometryRun {
    Draw(DrawRun),
    Program {
        sight: ProgramSight,
        runs: Vec<DrawRun>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PassStart {
    Clear(PassClear),
    CopyOf { source: usize, range: PixelRange },
    OverHostPixels(PassClear),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootStart {
    Planned,
    HostPixels,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    Geometry {
        target: usize,
        start: Option<PassStart>,
        runs: Vec<GeometryRun>,
    },
    Backdrop {
        target: usize,
        written: PixelRange,
        fades: Vec<FadeBelow>,
        blur: BlurJob,
        run: DrawRun,
    },
    Composite {
        source: usize,
        destination: usize,
        bounds: PixelRange,
        filter: Option<DrawRun>,
        blur: Option<BlurJob>,
        run: DrawRun,
    },
}

impl Shading {
    pub(crate) const fn samples_a_layer(self) -> bool {
        matches!(
            self,
            Self::Built(Brushing::Layer, _)
                | Self::Program(_, ProgramBrushing::Shape | ProgramBrushing::GlyphMask)
        )
    }

    pub(crate) const fn samples_textures(self, route: BlendRoute) -> bool {
        match self {
            Self::Built(Brushing::Shape, _) => route.reads_destination(),
            Self::Built(..) | Self::External(..) => true,
            Self::Program(..) => self.samples_a_layer(),
        }
    }
}

impl DrawRun {
    fn reads_the_destination(&self) -> bool {
        self.reads.is_some() || self.route.reads_destination()
    }
}

fn fade_mixes(fades: &[FadeBelow]) -> impl Iterator<Item = &DrawRun> {
    fades.iter().map(|fade| &fade.mix)
}

impl ProgramSight {
    fn runs(&self) -> impl Iterator<Item = &DrawRun> {
        fade_mixes(&self.fades).chain(self.blur.iter().map(|blur| &blur.blurred_over))
    }

    fn views_through_fades(&self) -> usize {
        views_read_through(&self.fades)
    }
}

fn views_read_through(fades: &[FadeBelow]) -> usize {
    let what_lies_below = 1;
    fades.len().max(what_lies_below)
}

impl GeometryRun {
    fn runs(&self) -> impl Iterator<Item = &DrawRun> {
        let (sight, runs) = match self {
            Self::Draw(run) => (None, std::slice::from_ref(run)),
            Self::Program { sight, runs } => (Some(sight), runs.as_slice()),
        };
        sight.into_iter().flat_map(ProgramSight::runs).chain(runs)
    }

    fn views_through_fades(&self) -> usize {
        match self {
            Self::Program { sight, .. } => sight.views_through_fades(),
            Self::Draw(_) => 0,
        }
    }
}

impl RootStart {
    pub(crate) const fn frame_start(self, clear: PassClear) -> PassStart {
        match self {
            Self::HostPixels => PassStart::OverHostPixels(clear),
            Self::Planned => PassStart::Clear(clear),
        }
    }
}

impl PassStart {
    const fn copies(&self) -> usize {
        match self {
            Self::CopyOf { .. } => 1,
            Self::Clear(_) | Self::OverHostPixels(_) => 0,
        }
    }
}

impl Step {
    pub(crate) fn runs(&self) -> Vec<&DrawRun> {
        match self {
            Self::Geometry { runs, .. } => runs.iter().flat_map(GeometryRun::runs).collect(),
            Self::Backdrop { fades, run, .. } => fade_mixes(fades).chain([run]).collect(),
            Self::Composite { filter, run, .. } => filter.iter().chain([run]).collect(),
        }
    }

    pub(crate) fn reads_the_destination(&self) -> bool {
        self.runs().into_iter().any(DrawRun::reads_the_destination)
    }

    pub(crate) fn blurs(&self) -> Vec<&BlurJob> {
        match self {
            Self::Geometry { runs, .. } => (runs.iter())
                .filter_map(|run| match run {
                    GeometryRun::Program { sight, .. } => sight.blur.as_ref().map(|blur| &blur.job),
                    GeometryRun::Draw(_) => None,
                })
                .collect(),
            Self::Backdrop { blur, .. } => vec![blur],
            Self::Composite { blur, .. } => blur.iter().collect(),
        }
    }

    pub(crate) fn views_through_fades(&self) -> usize {
        match self {
            Self::Geometry { runs, .. } => (runs.iter())
                .map(GeometryRun::views_through_fades)
                .max()
                .unwrap_or(0),
            Self::Backdrop { fades, .. } => views_read_through(fades),
            Self::Composite { filter, .. } => usize::from(filter.is_some()),
        }
    }

    pub(crate) fn copy_passes(&self) -> usize {
        let target_copies = match self {
            Self::Geometry { start, runs, .. } => {
                let programs = runs.iter().map(GeometryRun::views_through_fades);
                start.as_ref().map_or(0, PassStart::copies) + programs.sum::<usize>()
            }
            Self::Backdrop { fades, .. } => views_read_through(fades),
            Self::Composite { filter, .. } => usize::from(filter.is_some()),
        };
        let destination_copies = (self.runs().into_iter())
            .filter(|run| run.reads.is_some())
            .count();
        target_copies + destination_copies
    }
}

impl BlurJob {
    pub(crate) const fn passes(&self) -> usize {
        3 * self.levels + 2
    }

    pub(crate) const fn steps(&self) -> &'static [BlurStep] {
        if self.levels == 0 {
            &[BlurStep::ConvolveRows, BlurStep::ConvolveColumns]
        } else {
            &BlurStep::ALL
        }
    }
}

#[cfg(test)]
pub(crate) mod fixtures;
#[cfg(test)]
mod tests;
