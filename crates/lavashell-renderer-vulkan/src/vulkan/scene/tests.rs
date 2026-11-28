// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestError;
use lavashell_core::prelude::{Density, DpExt, PixelScale, Rect, Size, Viewport};
use lavashell_core::scene::tree::SceneTree;
use lavashell_renderer::test_scenes::{TEST_SURFACE, paint_scene_image};
use lavashell_renderer::test_surfaces::{TestSurface, WIDE_SURFACE, pixels};
use lavashell_renderer::{Error, Fonts, Painter, StreamFrames, SurfaceFrame};
use skia_safe::Canvas;

const SURFACE: TestSurface = TestSurface::new(8, 8);

fn paint(painter: &mut Painter, canvas: &Canvas, scene: &SceneImage) -> Result<(), Error> {
    paint_scene_image(painter, canvas, scene, SURFACE.bounds())
}

#[test]
fn a_scene_image_is_painted_only_on_a_canvas_of_the_renderer_that_imported_it()
-> Result<(), TestError> {
    let mut importer = VulkanRenderer::headless()?;
    let mut other = VulkanRenderer::headless()?;
    let mut painter = importer.painter(&Fonts::new(lavashell_renderer::SystemFonts::default()))?;
    let mut produced = importer.offscreen(SURFACE.pixel_size())?;
    let pending = importer.submit_scene(&mut produced, 1, Duration::ZERO)?;
    let scene = &pending.scene.content;

    let mut target = importer.offscreen(SURFACE.pixel_size())?;
    paint(&mut painter, target.canvas(), scene)?;

    let mut target = other.offscreen(SURFACE.pixel_size())?;
    let foreign = paint(&mut painter, target.canvas(), scene);
    assert!(matches!(
        foreign,
        Err(Error::SceneOfAnotherRenderer {
            canvas_owner: Some(_),
            ..
        })
    ));

    let mut raster = SURFACE.raster()?;
    let without_gpu = paint(&mut painter, raster.canvas(), scene);
    assert!(matches!(
        without_gpu,
        Err(Error::SceneOfAnotherRenderer {
            canvas_owner: None,
            ..
        })
    ));

    drop(pending);
    Ok(())
}

#[test]
fn a_scene_image_fills_a_target_drawn_at_a_wide_scale() -> Result<(), TestError> {
    let viewport = Viewport::new(Size::new(40.dp(), 30.dp()), Density::ONE);
    let scale = PixelScale::filling(viewport, WIDE_SURFACE.pixel_size())?;
    let size = scale.buffer_size(viewport)?;
    let mut gpu = VulkanRenderer::headless()?;
    let mut painter = gpu.painter(&Fonts::new(lavashell_renderer::SystemFonts::default()))?;
    let mut produced = gpu.offscreen(size)?;
    let _canvas_returned_for_chaining = produced.canvas().clear(skia_safe::Color::BLUE);
    let pending = gpu.submit_scene(&mut produced, 1, Duration::ZERO)?;
    let mut target = gpu.offscreen(size)?;
    let tree = SceneTree::default();
    let frame = SurfaceFrame {
        surface: TEST_SURFACE,
        tree: tree.at(Duration::ZERO),
        dp_to_output: scale.dp_to_output(viewport.density),
        damage: Some(Rect::from_size(viewport.size)),
        clear: skia_safe::Color::TRANSPARENT,
        scene: Some(&pending.scene.content),
        shape: None,
        streams: &StreamFrames::default(),
    };
    painter.paint_surface(target.canvas(), frame)?;
    assert!(
        pixels(&mut target)
            .iter()
            .all(|&pixel| pixel == [0, 0, 255, 255])
    );
    drop(pending);
    Ok(())
}
