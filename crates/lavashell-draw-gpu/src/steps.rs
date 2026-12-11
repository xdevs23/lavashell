// SPDX-License-Identifier: GPL-3.0-only
use crate::glyph_pages::AtlasPage;
use crate::pixel_ranges::covers_no_pixels;
use crate::uploaded_images::ImageKey;
use lavashell_draw::{BlendMode, BlurEdgeMode, ExternalImageId, PixelRange, ProgramId};
use lavashell_draw_shaders::{
    BlendRoute, BlurStep, Brushing, ExternalBrushing, ProgramBrushing, ShaderGroup,
};
use std::iter::successors;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shading<Sampling> {
    Built(Brushing, ShaderGroup),
    Program(ProgramId, ProgramBrushing),
    External(ExternalBrushing, Sampling),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ImageTexture<Sampling> {
    Uploaded(ImageKey),
    Atlas(AtlasPage),
    External {
        image: ExternalImageId,
        sampling: Sampling,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawRun<Sampling> {
    pub shading: Shading<Sampling>,
    pub mode: BlendMode,
    pub route: BlendRoute,
    pub instances: Range<u32>,
    pub reads: Option<PixelRange>,
    pub scissor: PixelRange,
    pub mask: Option<AtlasPage>,
    pub image: Option<ImageTexture<Sampling>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlurJob {
    pub read: PixelRange,
    pub written: PixelRange,
    pub levels: usize,
    pub edge: BlurEdgeMode,
    pub radius: u32,
    pub kernel_at: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlurPass {
    pub step: BlurStep,
    pub size: [u32; 2],
    pub written: PixelRange,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PassClear {
    pub color: [f32; 4],
    pub range: PixelRange,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FadeBelow<Sampling> {
    pub below: usize,
    pub mix: DrawRun<Sampling>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SightBlur<Sampling> {
    pub job: BlurJob,
    pub blurred_over: DrawRun<Sampling>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgramSight<Sampling> {
    pub fades: Vec<FadeBelow<Sampling>>,
    pub read: PixelRange,
    pub blur: Option<SightBlur<Sampling>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GeometryRun<Sampling> {
    Draw(DrawRun<Sampling>),
    Program {
        sight: ProgramSight<Sampling>,
        runs: Vec<DrawRun<Sampling>>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum PassStart {
    Clear(PassClear),
    CopyOf { source: usize, range: PixelRange },
    OverHostPixels(PassClear),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootStart {
    Planned,
    HostPixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackdropDraw<Sampling> {
    pub written: PixelRange,
    pub blur: BlurJob,
    pub run: DrawRun<Sampling>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BackdropBatch<Sampling> {
    pub first: BackdropDraw<Sampling>,
    pub more: Vec<BackdropDraw<Sampling>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step<Sampling> {
    Geometry {
        target: usize,
        start: Option<PassStart>,
        runs: Vec<GeometryRun<Sampling>>,
    },
    Backdrop {
        target: usize,
        fades: Vec<FadeBelow<Sampling>>,
        blurs: BackdropBatch<Sampling>,
        following: Vec<GeometryRun<Sampling>>,
    },
    Composite {
        source: usize,
        destination: usize,
        bounds: PixelRange,
        filter: Option<DrawRun<Sampling>>,
        blur: Option<BlurJob>,
        run: DrawRun<Sampling>,
    },
}

impl<Sampling> BackdropBatch<Sampling> {
    #[must_use]
    pub const fn one(first: BackdropDraw<Sampling>) -> Self {
        Self {
            first,
            more: Vec::new(),
        }
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        1 + self.more.len()
    }

    pub fn push(&mut self, draw: BackdropDraw<Sampling>) {
        self.more.push(draw);
    }

    pub fn iter(&self) -> impl Iterator<Item = &BackdropDraw<Sampling>> {
        std::iter::once(&self.first).chain(&self.more)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut BackdropDraw<Sampling>> {
        std::iter::once(&mut self.first).chain(&mut self.more)
    }
}

impl<Sampling: Copy> Shading<Sampling> {
    pub const fn samples_a_layer(self) -> bool {
        matches!(
            self,
            Self::Built(Brushing::Layer, _)
                | Self::Program(_, ProgramBrushing::Shape | ProgramBrushing::GlyphMask)
        )
    }

    pub const fn samples_textures(self, route: BlendRoute) -> bool {
        match self {
            Self::Built(Brushing::Shape, _) => route.reads_destination(),
            Self::Built(..) | Self::External(..) => true,
            Self::Program(..) => self.samples_a_layer(),
        }
    }
}

impl<Sampling> DrawRun<Sampling> {
    fn reads_the_destination(&self) -> bool {
        self.reads.is_some() || self.route.reads_destination()
    }
}

fn fade_mixes<Sampling>(fades: &[FadeBelow<Sampling>]) -> impl Iterator<Item = &DrawRun<Sampling>> {
    fades.iter().map(|fade| &fade.mix)
}

fn fade_mixes_mut<Sampling>(
    fades: &mut [FadeBelow<Sampling>],
) -> impl Iterator<Item = &mut DrawRun<Sampling>> {
    fades.iter_mut().map(|fade| &mut fade.mix)
}

fn program_blurs<Sampling>(runs: &[GeometryRun<Sampling>]) -> impl Iterator<Item = &BlurJob> {
    runs.iter().filter_map(|run| match run {
        GeometryRun::Program { sight, .. } => sight.blur.as_ref().map(|blur| &blur.job),
        GeometryRun::Draw(_) => None,
    })
}

impl<Sampling> ProgramSight<Sampling> {
    fn runs(&self) -> impl Iterator<Item = &DrawRun<Sampling>> {
        fade_mixes(&self.fades).chain(self.blur.iter().map(|blur| &blur.blurred_over))
    }

    fn runs_mut(&mut self) -> impl Iterator<Item = &mut DrawRun<Sampling>> {
        fade_mixes_mut(&mut self.fades)
            .chain(self.blur.iter_mut().map(|blur| &mut blur.blurred_over))
    }

    fn views_through_fades(&self) -> usize {
        views_read_through(&self.fades)
    }
}

fn views_read_through<Sampling>(fades: &[FadeBelow<Sampling>]) -> usize {
    let what_lies_below = 1;
    fades.len().max(what_lies_below)
}

impl<Sampling> GeometryRun<Sampling> {
    fn runs(&self) -> impl Iterator<Item = &DrawRun<Sampling>> {
        let (sight, runs) = match self {
            Self::Draw(run) => (None, std::slice::from_ref(run)),
            Self::Program { sight, runs } => (Some(sight), runs.as_slice()),
        };
        sight.into_iter().flat_map(ProgramSight::runs).chain(runs)
    }

    fn runs_mut(&mut self) -> impl Iterator<Item = &mut DrawRun<Sampling>> {
        let (sight, runs) = match self {
            Self::Draw(run) => (None, std::slice::from_mut(run)),
            Self::Program { sight, runs } => (Some(sight), runs.as_mut_slice()),
        };
        sight
            .into_iter()
            .flat_map(ProgramSight::runs_mut)
            .chain(runs)
    }

    fn views_through_fades(&self) -> usize {
        match self {
            Self::Program { sight, .. } => sight.views_through_fades(),
            Self::Draw(_) => 0,
        }
    }
}

impl RootStart {
    #[must_use]
    pub const fn frame_start(self, clear: PassClear) -> PassStart {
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

impl<Sampling> Step<Sampling> {
    pub fn runs(&self) -> Vec<&DrawRun<Sampling>> {
        match self {
            Self::Geometry { runs, .. } => runs.iter().flat_map(GeometryRun::runs).collect(),
            Self::Backdrop {
                fades,
                blurs,
                following,
                ..
            } => fade_mixes(fades)
                .chain(blurs.iter().map(|backdrop| &backdrop.run))
                .chain(following.iter().flat_map(GeometryRun::runs))
                .collect(),
            Self::Composite { filter, run, .. } => filter.iter().chain([run]).collect(),
        }
    }

    pub fn runs_mut(&mut self) -> Vec<&mut DrawRun<Sampling>> {
        match self {
            Self::Geometry { runs, .. } => {
                runs.iter_mut().flat_map(GeometryRun::runs_mut).collect()
            }
            Self::Backdrop {
                fades,
                blurs,
                following,
                ..
            } => fade_mixes_mut(fades)
                .chain(blurs.iter_mut().map(|backdrop| &mut backdrop.run))
                .chain(following.iter_mut().flat_map(GeometryRun::runs_mut))
                .collect(),
            Self::Composite { filter, run, .. } => filter.iter_mut().chain([run]).collect(),
        }
    }

    pub fn reads_the_destination(&self) -> bool {
        self.runs().into_iter().any(DrawRun::reads_the_destination)
    }

    pub fn blurs(&self) -> Vec<&BlurJob> {
        match self {
            Self::Geometry { runs, .. } => program_blurs(runs).collect(),
            Self::Backdrop {
                blurs, following, ..
            } => blurs
                .iter()
                .map(|backdrop| &backdrop.blur)
                .chain(program_blurs(following))
                .collect(),
            Self::Composite { blur, .. } => blur.iter().collect(),
        }
    }

    pub fn views_through_fades(&self) -> usize {
        match self {
            Self::Geometry { runs, .. } => (runs.iter())
                .map(GeometryRun::views_through_fades)
                .max()
                .unwrap_or(0),
            Self::Backdrop {
                fades, following, ..
            } => (following.iter())
                .map(GeometryRun::views_through_fades)
                .max()
                .unwrap_or(0)
                .max(fades.len()),
            Self::Composite { filter, .. } => usize::from(filter.is_some()),
        }
    }

    pub fn copy_passes(&self) -> usize {
        let target_copies = match self {
            Self::Geometry { start, runs, .. } => {
                let programs = runs.iter().map(GeometryRun::views_through_fades);
                start.as_ref().map_or(0, PassStart::copies) + programs.sum::<usize>()
            }
            Self::Backdrop {
                fades, following, ..
            } => {
                let programs = following.iter().map(GeometryRun::views_through_fades);
                fades.len() + programs.sum::<usize>()
            }
            Self::Composite { filter, .. } => usize::from(filter.is_some()),
        };
        let destination_copies = (self.runs().into_iter())
            .filter(|run| run.reads.is_some())
            .count();
        target_copies + destination_copies
    }
}

fn upsample_source_axis(needed: &Range<u32>, coarse_size: u32) -> Range<u32> {
    if needed.start >= needed.end || coarse_size == 0 {
        return 0..0;
    }
    let start = (needed.start.saturating_sub(1) / 2).min(coarse_size);
    let end = ((needed.end / 2).saturating_add(1)).min(coarse_size);
    start..end.max(start)
}

fn upsample_source_range(needed: &PixelRange, coarse_size: [u32; 2]) -> PixelRange {
    PixelRange {
        columns: upsample_source_axis(&needed.columns, coarse_size[0]),
        rows: upsample_source_axis(&needed.rows, coarse_size[1]),
    }
}

fn convolve_rows_written(need: &PixelRange, height: u32, radius: u32) -> PixelRange {
    if covers_no_pixels(need) {
        return need.clone();
    }
    PixelRange {
        columns: need.columns.clone(),
        rows: need.rows.start.saturating_sub(radius)
            ..need.rows.end.saturating_add(radius).min(height),
    }
}

impl BlurJob {
    #[must_use]
    pub const fn read_size(&self) -> [u32; 2] {
        [
            self.read
                .columns
                .end
                .saturating_sub(self.read.columns.start),
            self.read.rows.end.saturating_sub(self.read.rows.start),
        ]
    }

    #[must_use]
    pub const fn scratch_size(&self) -> [u32; 2] {
        let [width, height] = self.read_size();
        if self.levels == 0 {
            [width, height]
        } else {
            [width.div_ceil(2), height.div_ceil(2)]
        }
    }

    fn local_written(&self) -> PixelRange {
        let axis = |written: &Range<u32>, read: &Range<u32>| {
            let start = written.start.clamp(read.start, read.end) - read.start;
            let end = written.end.clamp(read.start, read.end) - read.start;
            start..end.max(start)
        };
        PixelRange {
            columns: axis(&self.written.columns, &self.read.columns),
            rows: axis(&self.written.rows, &self.read.rows),
        }
    }

    #[must_use]
    pub fn pass_sequence(&self) -> Vec<BlurPass> {
        let halved = |[width, height]: [u32; 2]| [width.div_ceil(2), height.div_ceil(2)];
        let sizes: Vec<[u32; 2]> = successors(Some(self.read_size()), |&size| Some(halved(size)))
            .take(self.levels + 1)
            .collect();
        let mut needed = Vec::with_capacity(self.levels + 1);
        let mut current = self.local_written();
        needed.push(current.clone());
        for &size in &sizes[1..] {
            current = upsample_source_range(&current, size);
            needed.push(current.clone());
        }
        let coarsest = sizes[self.levels];
        let coarsest_need = &needed[self.levels];
        let downsamples = sizes[1..].iter().map(|&size| BlurPass {
            step: BlurStep::Downsample,
            size,
            written: PixelRange {
                columns: 0..size[0],
                rows: 0..size[1],
            },
        });
        let convolutions = [
            BlurPass {
                step: BlurStep::ConvolveRows,
                size: coarsest,
                written: convolve_rows_written(coarsest_need, coarsest[1], self.radius),
            },
            BlurPass {
                step: BlurStep::ConvolveColumns,
                size: coarsest,
                written: coarsest_need.clone(),
            },
        ];
        let upsamples = (1..self.levels).rev().map(|level| BlurPass {
            step: BlurStep::Upsample,
            size: sizes[level],
            written: needed[level].clone(),
        });
        downsamples.chain(convolutions).chain(upsamples).collect()
    }
}

#[cfg(test)]
mod tests;
