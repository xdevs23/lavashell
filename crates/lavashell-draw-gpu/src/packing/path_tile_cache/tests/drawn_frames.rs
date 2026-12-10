// SPDX-License-Identifier: GPL-3.0-only
use super::{
    PathTileTestFailure, STAR, bin_from_scratch, lower_fill, trace_curved_drop, trace_polygon,
};
use crate::error::GpuDrawError;
use crate::frame_inputs::{BoundExternalImages, ProgramSupport, RootInputs, SampledExternal};
use crate::instance_space::InstanceSpace;
use crate::packing::path_tiles::PathTiles;
use crate::packing::{FrameData, FrameShading, PathTileCache, PieceRouting, SurfacePacking};
use crate::staged_bytes::{MaskStaging, TexelStaging};
use crate::steps::RootStart;
use lavashell_draw::{
    AtlasFormat, Clip, ClipShape, ClipSide, ExternalImageId, FillRule, FramePlanner, FrameSession,
    FramesInFlight, GlyphAtlas, GlyphAtlasHost, OutputHeadroom, Paint, PathCache, PathData,
    PixelExtent, PixelRect, ProgramId, RoundedRect, WorkingColor,
};
use lavashell_draw_shaders::{DualSource, Partition};
use lavashell_test_draw_gpu::StandInSampling;
use std::num::NonZeroUsize;
use std::sync::Arc;

const SIDE: u32 = 128;

struct DrawnPath {
    tiles: Arc<PathTiles>,
    uploaded_bytes: usize,
}

struct UnlimitedAtlasHost;

struct NoExternalImages;

struct NoPrograms;

struct PackedSurface {
    atlas: GlyphAtlas,
    space: InstanceSpace<StandInSampling, ()>,
    path_tiles: PathTileCache,
}

struct PathFrames {
    frame: FrameData<StandInSampling>,
    partition: Partition,
    packed_frames: u64,
}

impl GlyphAtlasHost for UnlimitedAtlasHost {
    fn largest_image_side(&self) -> u32 {
        SIDE
    }

    fn frames_in_flight(&self) -> FramesInFlight {
        FramesInFlight::default()
    }

    fn spare_memory_bytes(&self) -> Option<u64> {
        None
    }
}

impl BoundExternalImages for NoExternalImages {
    type Sampling = StandInSampling;

    fn sampled(&self, _: &ExternalImageId) -> Option<SampledExternal<StandInSampling>> {
        None
    }
}

impl ProgramSupport for NoPrograms {
    fn draws_program(&self, _: ProgramId) -> bool {
        false
    }
}

fn mask_staging() -> Result<MaskStaging, GpuDrawError> {
    MaskStaging::new(|format| {
        let texel_bytes = match format {
            AtlasFormat::R8 => NonZeroUsize::MIN,
            AtlasFormat::R16F => NonZeroUsize::MIN.saturating_add(1),
            AtlasFormat::Rgba8 | AtlasFormat::Rgba8Srgb => NonZeroUsize::MIN.saturating_add(3),
            AtlasFormat::Rgba16F => NonZeroUsize::MIN.saturating_add(7),
        };
        Ok(TexelStaging {
            texel_bytes: texel_bytes.get(),
            offset_alignment: texel_bytes,
        })
    })
}

impl PackedSurface {
    fn new() -> Self {
        Self {
            atlas: GlyphAtlas::new(&UnlimitedAtlasHost),
            space: InstanceSpace::new(()),
            path_tiles: PathTileCache::default(),
        }
    }

    fn find_sole_cached_tiles(&self) -> Result<Arc<PathTiles>, PathTileTestFailure> {
        let mut binned = self.path_tiles.binned.values();
        match (binned.next(), binned.next()) {
            (Some(cached), None) => Ok(Arc::clone(&cached.tiles)),
            _ => Err(PathTileTestFailure::NoSoleCachedPath),
        }
    }
}

impl PathFrames {
    fn new() -> Result<Self, GpuDrawError> {
        Ok(Self {
            frame: FrameData::new(mask_staging()?),
            partition: Partition::full(),
            packed_frames: 0,
        })
    }

    fn fill(
        &mut self,
        surface: &mut PackedSurface,
        path: &Arc<PathData>,
    ) -> Result<DrawnPath, PathTileTestFailure> {
        let mut session = FrameSession::default();
        let extent = PixelExtent::new(SIDE, SIDE)?;
        let mut draft = session.begin(extent);
        let fill = RoundedRect::sharp(PixelRect::from_extent(extent));
        let clip = Clip {
            shape: ClipShape::Path {
                path: Arc::clone(path),
                rule: FillRule::NonZero,
            },
            side: ClipSide::Inside,
        };
        draft.draw(|leaf| {
            leaf.clipped(clip, |inside| {
                inside.fill_rounded_rect(
                    fill,
                    Paint::solid(WorkingColor::from_srgb_u8(200, 40, 90, 255)),
                );
            });
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let progress = FramesInFlight::new(self.packed_frames, self.packed_frames)?;
        surface.atlas.start_frame(&UnlimitedAtlasHost);
        surface.space.start_frame();
        self.frame.pack_in_space(
            &plan,
            FrameShading {
                dual_source: DualSource::Supported,
                programs: &NoPrograms,
                routing: PieceRouting {
                    partition: &self.partition,
                    workload: None,
                },
            },
            RootInputs {
                external: &NoExternalImages,
                start: RootStart::Planned,
                output_headroom: OutputHeadroom::Unbounded,
            },
            SurfacePacking {
                atlas: &mut surface.atlas,
                space: &mut surface.space,
                path_tiles: &mut surface.path_tiles,
            },
            progress,
            crate::WorkingSpace::LinearRec2020,
        )?;
        surface.atlas.commit_frame();
        surface.space.commit_frame();
        self.packed_frames += 1;
        Ok(DrawnPath {
            tiles: surface.find_sole_cached_tiles()?,
            uploaded_bytes: self.frame.uploaded_bytes(),
        })
    }
}

fn bin_fill_from_scratch(path: &Arc<PathData>) -> Result<PathTiles, PathTileTestFailure> {
    let shape = lower_fill(path, FillRule::NonZero, &mut PathCache::default())?;
    Ok(bin_from_scratch(&shape)?)
}

#[test]
fn frames_packed_for_one_surface_reuse_the_tiles_of_a_path_until_a_frame_leaves_it_undrawn()
-> Result<(), PathTileTestFailure> {
    let mut frames = PathFrames::new()?;
    let mut surface = PackedSurface::new();
    let (star, curve) = (trace_polygon(&STAR)?, trace_curved_drop(1.0)?);
    let first = frames.fill(&mut surface, &star)?;
    assert_eq!(*first.tiles, bin_fill_from_scratch(&star)?);
    for repeated in [
        frames.fill(&mut surface, &star)?,
        frames.fill(&mut surface, &star)?,
    ] {
        assert!(Arc::ptr_eq(&repeated.tiles, &first.tiles));
        assert_eq!(repeated.uploaded_bytes, first.uploaded_bytes);
    }
    let other = frames.fill(&mut surface, &curve)?;
    assert_eq!(*other.tiles, bin_fill_from_scratch(&curve)?);
    assert_eq!(Arc::strong_count(&first.tiles), 1);
    Ok(())
}

#[test]
fn surfaces_drawn_in_turn_keep_the_tiles_of_their_own_paths_without_evicting_each_other()
-> Result<(), PathTileTestFailure> {
    let mut frames = PathFrames::new()?;
    let (mut star_surface, mut curve_surface) = (PackedSurface::new(), PackedSurface::new());
    let (star, curve) = (trace_polygon(&STAR)?, trace_curved_drop(1.0)?);
    let star_first = frames.fill(&mut star_surface, &star)?;
    let curve_first = frames.fill(&mut curve_surface, &curve)?;
    let star_again = frames.fill(&mut star_surface, &star)?;
    let curve_again = frames.fill(&mut curve_surface, &curve)?;
    assert_eq!(*star_first.tiles, bin_fill_from_scratch(&star)?);
    assert_eq!(*curve_first.tiles, bin_fill_from_scratch(&curve)?);
    assert!(Arc::ptr_eq(&star_again.tiles, &star_first.tiles));
    assert!(Arc::ptr_eq(&curve_again.tiles, &curve_first.tiles));
    assert_eq!(star_again.uploaded_bytes, star_first.uploaded_bytes);
    assert_eq!(curve_again.uploaded_bytes, curve_first.uploaded_bytes);
    Ok(())
}
