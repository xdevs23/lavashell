// SPDX-License-Identifier: GPL-3.0-only
use super::{
    PathTileTestFailure, STAR, bin_from_scratch, lower_fill, trace_curved_drop, trace_polygon,
};
use crate::VulkanDrawBackend;
use crate::packing::path_tiles::PathTiles;
use crate::test_device::{DeviceTestFailure, create_render_target, open_test_device};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, FillRule, FramePlanner, FrameSession, Paint, PathCache, PathData, PixelExtent,
    ProgramLayer, WorkingColor,
};
use lavashell_vulkan::{Device, PipelineCache, RenderTarget};
use std::sync::Arc;

const SIDE: u32 = 128;

struct DrawnPath {
    tiles: Arc<PathTiles>,
    uploaded_bytes: usize,
}

struct PathSurfaces {
    backend: VulkanDrawBackend,
    device: Arc<Device>,
}

impl PathSurfaces {
    fn open() -> Result<Self, DeviceTestFailure> {
        let device = open_test_device()?;
        let backend = VulkanDrawBackend::new(
            &PipelineCache::new(&device, None)?,
            &ProgramLayer::default(),
        )?;
        Ok(Self { backend, device })
    }

    fn create_surface(&self) -> Result<RenderTarget, DeviceTestFailure> {
        create_render_target(
            &self.device,
            vk::Extent2D {
                width: SIDE,
                height: SIDE,
            },
        )
    }

    fn fill(
        &mut self,
        surface: &mut RenderTarget,
        path: &Arc<PathData>,
    ) -> Result<DrawnPath, DeviceTestFailure> {
        let mut session = FrameSession::default();
        let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
        draft.draw(|leaf| {
            leaf.fill_path(
                Arc::clone(path),
                FillRule::NonZero,
                Paint::solid(WorkingColor::from_srgb_u8(200, 40, 90, 255)),
            );
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let completed = self.backend.execute_plan(surface, &plan)?;
        Ok(DrawnPath {
            tiles: self.find_sole_cached_tiles(surface)?,
            uploaded_bytes: completed.metrics.uploaded_bytes,
        })
    }

    fn find_sole_cached_tiles(
        &self,
        surface: &RenderTarget,
    ) -> Result<Arc<PathTiles>, DeviceTestFailure> {
        let state = (self.backend.renders.get(surface.key()))
            .map(|drawn| &drawn.state)
            .ok_or(DeviceTestFailure::Missing("state of the drawn surface"))?;
        let mut binned = state.path_tiles.binned.values();
        match (binned.next(), binned.next()) {
            (Some(cached), None) => Ok(Arc::clone(&cached.tiles)),
            _ => Err(DeviceTestFailure::Missing(
                "sole path in the tile cache of the drawn surface",
            )),
        }
    }
}

fn bin_fill_from_scratch(path: &Arc<PathData>) -> Result<PathTiles, PathTileTestFailure> {
    let shape = lower_fill(path, FillRule::NonZero, &mut PathCache::default())?;
    Ok(bin_from_scratch(&shape)?)
}

#[test]
fn frames_packed_for_one_surface_reuse_the_tiles_of_a_path_until_a_frame_leaves_it_undrawn()
-> Result<(), PathTileTestFailure> {
    let mut surfaces = PathSurfaces::open()?;
    let mut surface = surfaces.create_surface()?;
    let (star, curve) = (trace_polygon(&STAR)?, trace_curved_drop(1.0)?);
    let first = surfaces.fill(&mut surface, &star)?;
    assert_eq!(*first.tiles, bin_fill_from_scratch(&star)?);
    for repeated in [
        surfaces.fill(&mut surface, &star)?,
        surfaces.fill(&mut surface, &star)?,
    ] {
        assert!(Arc::ptr_eq(&repeated.tiles, &first.tiles));
        assert_eq!(repeated.uploaded_bytes, first.uploaded_bytes);
    }
    let other = surfaces.fill(&mut surface, &curve)?;
    assert_eq!(*other.tiles, bin_fill_from_scratch(&curve)?);
    assert_eq!(Arc::strong_count(&first.tiles), 1);
    Ok(())
}

#[test]
fn surfaces_drawn_in_turn_keep_the_tiles_of_their_own_paths_without_evicting_each_other()
-> Result<(), PathTileTestFailure> {
    let mut surfaces = PathSurfaces::open()?;
    let (mut star_surface, mut curve_surface) =
        (surfaces.create_surface()?, surfaces.create_surface()?);
    let (star, curve) = (trace_polygon(&STAR)?, trace_curved_drop(1.0)?);
    let star_first = surfaces.fill(&mut star_surface, &star)?;
    let curve_first = surfaces.fill(&mut curve_surface, &curve)?;
    let star_again = surfaces.fill(&mut star_surface, &star)?;
    let curve_again = surfaces.fill(&mut curve_surface, &curve)?;
    assert_eq!(*star_first.tiles, bin_fill_from_scratch(&star)?);
    assert_eq!(*curve_first.tiles, bin_fill_from_scratch(&curve)?);
    assert!(Arc::ptr_eq(&star_again.tiles, &star_first.tiles));
    assert!(Arc::ptr_eq(&curve_again.tiles, &curve_first.tiles));
    assert_eq!(star_again.uploaded_bytes, star_first.uploaded_bytes);
    assert_eq!(curve_again.uploaded_bytes, curve_first.uploaded_bytes);
    Ok(())
}
