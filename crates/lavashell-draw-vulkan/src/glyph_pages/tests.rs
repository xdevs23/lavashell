// SPDX-License-Identifier: GPL-3.0-only
use crate::VulkanDrawBackend;
use crate::test_device::{
    DeviceTestFailure, copy_offset_alignment, create_render_target, open_test_device,
};
use ash::vk;
use lavashell_draw::{
    CanvasBackend, DrawError, FramePlanner, FrameSession, GlyphFaceId, GlyphMaskKey, GlyphMaskKind,
    GlyphMasks, GlyphPositioning, GlyphRun, Paint, PathCommand, PathContour, PathData, PixelExtent,
    PixelRect, PositionedGlyph, PositiveScalar, ProgramLayer, ReadbackRequest, RunGlyph,
    SubpixelOrigin, VectorPoint, WorkingColor,
};
use lavashell_error_chain::erased_failure::ErasedFailure;
use lavashell_vulkan::{ColorFormat, PipelineCache, RenderTarget};
use std::ops::Range;
use std::sync::Arc;

const SIDE: u32 = 64;

struct RightTriangle;

impl GlyphMasks for RightTriangle {
    fn outline(&self, key: &GlyphMaskKey) -> Result<Option<PathData>, ErasedFailure> {
        let side = key.size.get() / 2.0;
        let corner = |x: f64, y: f64| VectorPoint::new(x * side, -y * side);
        let corners = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0)];
        let [first, second, third] = corners.map(|corner| corner.map_err(ErasedFailure::of));
        Ok(Some(PathData::from_contours(vec![PathContour::new(vec![
            PathCommand::MoveTo(first?),
            PathCommand::LineTo(second?),
            PathCommand::LineTo(third?),
            PathCommand::Close,
        ])])))
    }
}

fn keys(face: GlyphFaceId, glyphs: Range<u32>) -> Result<Vec<GlyphMaskKey>, DrawError> {
    glyphs
        .map(|glyph| {
            Ok(GlyphMaskKey {
                face,
                glyph,
                size: PositiveScalar::new(12.0)?,
                subpixel: SubpixelOrigin::Zero,
                kind: GlyphMaskKind::Grayscale,
            })
        })
        .collect()
}

fn mask_texels(keys: &[GlyphMaskKey]) -> Result<Vec<usize>, DeviceTestFailure> {
    let mut texels = Vec::new();
    for key in keys {
        let mask = RightTriangle
            .rasterize(key)
            .map_err(|failure| DrawError::RasterizeGlyph { key: *key, failure })?;
        texels.extend(mask.map(|mask| mask.extent().pixel_count()));
    }
    Ok(texels)
}

fn mask_bytes(keys: &[GlyphMaskKey]) -> Result<usize, DeviceTestFailure> {
    Ok(mask_texels(keys)?.into_iter().sum())
}

fn staged_mask_bytes(keys: &[GlyphMaskKey], alignment: usize) -> Result<usize, DeviceTestFailure> {
    Ok((mask_texels(keys)?.into_iter())
        .fold(0, |end, texels| end.next_multiple_of(alignment) + texels))
}

struct Surface {
    backend: VulkanDrawBackend,
    target: RenderTarget,
}

impl Surface {
    fn draw(&mut self, keys: &[GlyphMaskKey]) -> Result<usize, DeviceTestFailure> {
        let glyphs = (keys.iter().zip(0_u32..))
            .map(|(key, column)| {
                let origin = VectorPoint::new(2.0 + f64::from(column % 8) * 7.0, 8.0)?;
                let side = key.size.get() / 2.0;
                Ok(PositionedGlyph {
                    glyph: RunGlyph {
                        face: key.face,
                        glyph: key.glyph,
                        size: key.size,
                    },
                    origin,
                    ink: PixelRect::from_edges(
                        origin.x(),
                        origin.y() - side,
                        origin.x() + side,
                        origin.y(),
                    )?,
                })
            })
            .collect::<Result<Vec<_>, DrawError>>()?;
        let run = GlyphRun::new(
            glyphs,
            GlyphPositioning::QuarterPixel,
            GlyphMaskKind::Grayscale,
            Arc::new(RightTriangle),
        )?;
        let mut session = FrameSession::default();
        let mut draft = session.begin(PixelExtent::new(SIDE, SIDE)?);
        draft.draw(|leaf| {
            if let Some(run) = run {
                leaf.draw_glyphs(
                    Arc::new(run),
                    Paint::solid(WorkingColor::from_srgb_u8(240, 240, 240, 255)),
                );
            }
        });
        let plan = FramePlanner::default().plan(draft.finish_borrowed())?;
        let completed =
            (self.backend).execute_plan(&mut self.target, &plan, ReadbackRequest::None)?;
        Ok(completed.metrics.uploaded_bytes)
    }

    fn pages(&self) -> impl Iterator<Item = &super::PageImage> {
        (self.backend.renders.get(&self.target.key()))
            .into_iter()
            .flat_map(|surface| surface.state.images.glyphs().pages.values())
    }

    fn held_pages(&self) -> usize {
        self.pages().count()
    }

    fn held_page_area(&self) -> Result<usize, DrawError> {
        (self.pages())
            .map(|page| Ok(PixelExtent::new(page.side, page.side)?.pixel_count()))
            .sum()
    }
}

#[test]
fn a_mask_uploads_once_and_its_page_goes_once_every_frame_that_read_it_finished()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut surface = Surface {
        backend: VulkanDrawBackend::new(
            &PipelineCache::new(&device, None)?,
            &ProgramLayer::default(),
        )?,
        target: create_render_target(
            &device,
            vk::Extent2D {
                width: SIDE,
                height: SIDE,
            },
        )?,
    };
    let face = GlyphFaceId::next().ok_or(DeviceTestFailure::FaceIdsUsedUp)?;
    let shown = keys(face, 0..4)?;
    let first = surface.draw(&shown)?;
    let again = surface.draw(&shown)?;
    let alignment = copy_offset_alignment(&device, ColorFormat::R8Unorm)?;
    assert_eq!(first - again, staged_mask_bytes(&shown, alignment)?);
    assert!(surface.held_pages() > 0);
    device.wait_idle()?;
    let _nothing_to_upload: usize = surface.draw(&[])?;
    assert_eq!(surface.held_pages(), 0);
    Ok(())
}

#[test]
fn a_short_line_of_text_gets_pages_no_larger_than_the_square_holding_the_line()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut surface = Surface {
        backend: VulkanDrawBackend::new(
            &PipelineCache::new(&device, None)?,
            &ProgramLayer::default(),
        )?,
        target: create_render_target(
            &device,
            vk::Extent2D {
                width: SIDE,
                height: SIDE,
            },
        )?,
    };
    let face = GlyphFaceId::next().ok_or(DeviceTestFailure::FaceIdsUsedUp)?;
    let line = keys(face, 0..8)?;
    let _uploaded: usize = surface.draw(&line)?;
    let line_area = u32::try_from(mask_bytes(&line)?)?;
    let root = line_area.isqrt();
    let side_holding_the_line = (root + u32::from(root * root < line_area)).next_power_of_two();
    let sides: Vec<u32> = surface.pages().map(|page| page.side).collect();
    assert_ne!(sides, []);
    assert!(
        sides.iter().all(|&side| side <= side_holding_the_line),
        "{sides:?} for a line of {line_area} mask pixels"
    );
    Ok(())
}

#[test]
fn the_pages_of_a_surface_grow_to_hold_a_larger_working_set_of_masks()
-> Result<(), DeviceTestFailure> {
    let device = open_test_device()?;
    let mut surface = Surface {
        backend: VulkanDrawBackend::new(
            &PipelineCache::new(&device, None)?,
            &ProgramLayer::default(),
        )?,
        target: create_render_target(
            &device,
            vk::Extent2D {
                width: SIDE,
                height: SIDE,
            },
        )?,
    };
    let face = GlyphFaceId::next().ok_or(DeviceTestFailure::FaceIdsUsedUp)?;
    let _first_frame: usize = surface.draw(&keys(face, 0..1)?)?;
    let small = surface.held_page_area()?;
    let many = keys(face, 0..300)?;
    let _grown: usize = surface.draw(&many)?;
    let grown = surface.held_page_area()?;
    assert!(grown >= mask_bytes(&many)?);
    assert!(grown > small);
    Ok(())
}
