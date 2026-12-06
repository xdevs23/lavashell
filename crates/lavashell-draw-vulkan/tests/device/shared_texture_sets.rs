// SPDX-License-Identifier: GPL-3.0-only
use super::glyphs::{Line, ink};
use super::images::{brush, patterned_image};
use super::parity::solid;
use super::{
    VulkanTestFailure, on_target, parity_on_target, record, rect, rounded, with_test_device,
};
use lavashell_draw::{
    BackdropBlur, BlendMode, BlurEdgeMode, FramePlanner, FrameSceneRef, FrameSession,
    GlyphMaskKind, Group, ImageHandle, ImageSampling, PixelExtent, PositiveScalar, UnitInterval,
};

const SIDE: u32 = 96;

struct Composition {
    image: ImageHandle,
    groups: bool,
    shift: f64,
}

fn draw_composition<'session>(
    session: &'session mut FrameSession,
    composition: &Composition,
) -> Result<FrameSceneRef<'session>, VulkanTestFailure> {
    let shift = composition.shift;
    let plain = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..6, [4.3 + shift, 18.6]).run()?;
    let overlaid =
        Line::quarter_pixel(GlyphMaskKind::Grayscale, 6..12, [6.1, 40.2 + shift]).run()?;
    let layered = Line::quarter_pixel(GlyphMaskKind::Grayscale, 0..4, [44.7, 62.4]).run()?;
    let multiplied = Line::quarter_pixel(GlyphMaskKind::Grayscale, 12..16, [8.2, 86.3]).run()?;
    let picture = brush(
        &composition.image,
        rect(52.0 - shift, 4.0, 90.0 - shift, 34.0)?,
        ImageSampling::Linear,
    );
    let layered_picture = brush(
        &composition.image,
        rect(40.5, 44.0, 70.0, 70.5)?,
        ImageSampling::Nearest,
    );
    let card = rounded([2.0, 2.0, 60.0 + shift, 50.0], 6.0)?;
    let hued = rounded([30.0, 24.0, 80.0, 58.0], 9.0)?;
    let layer_card = rounded([36.0, 40.0, 92.0, 92.0], 8.0)?;
    let multiplied_card = rounded([4.0, 70.0, 50.0, 94.0], 5.0)?;
    let frost = BackdropBlur {
        region: rounded([60.0, 6.0, 94.0, 30.0], 4.0)?,
        sigma: PositiveScalar::new(2.0)?,
        edge_mode: BlurEdgeMode::Clamp,
        tint: None,
    };
    let faded = Group::with_opacity(UnitInterval::new(0.6)?);
    let multiply = Group {
        blend: BlendMode::Multiply,
        ..Group::with_opacity(UnitInterval::new(0.85)?)
    };
    let groups = composition.groups;
    Ok(record(session, PixelExtent::new(SIDE, SIDE)?, |draft| {
        draft.draw(|leaf| {
            leaf.fill_rounded_rect(card, solid(70, 150, 230, 255));
            leaf.draw_glyphs(plain, ink());
            leaf.draw_image(picture);
            leaf.fill_rounded_rect(hued, solid(240, 90, 60, 200).with_blend(BlendMode::Hue));
            leaf.draw_glyphs(overlaid, ink().with_blend(BlendMode::Overlay));
            if groups {
                leaf.grouped(faded, |layer| {
                    layer.fill_rounded_rect(layer_card, solid(250, 230, 80, 230));
                    layer.draw_glyphs(layered, solid(20, 30, 60, 255));
                    layer.draw_image(layered_picture);
                });
                leaf.grouped(multiply, |isolated| {
                    isolated.fill_rounded_rect(multiplied_card, solid(200, 120, 250, 220));
                    isolated.draw_glyphs(multiplied, ink());
                });
                leaf.backdrop_blur(frost);
            }
        });
    }))
}

#[test]
fn vulkan_matches_reference_on_shapes_glyphs_images_layers_and_destination_reads_across_frames()
-> Result<(), VulkanTestFailure> {
    let image = patterned_image(9, 7)?;
    let frames =
        [(true, 0.0), (false, 3.25), (true, 5.5), (true, 0.0)].map(|(groups, shift)| Composition {
            image: image.clone(),
            groups,
            shift,
        });
    with_test_device(|test_device| {
        on_target(
            test_device,
            PixelExtent::new(SIDE, SIDE)?,
            |test_device, target| {
                for (frame, composition) in frames.iter().enumerate() {
                    let mut session = FrameSession::default();
                    let scene = draw_composition(&mut session, composition)?;
                    let planned = FramePlanner::default().plan(scene)?.metrics();
                    assert_eq!(planned.folded_groups, 0);
                    assert_eq!(planned.offscreen_targets > 0, composition.groups);
                    parity_on_target(test_device, target, scene)?
                        .assert_within_bounds(&format!("mixed frame {frame}"));
                }
                Ok(())
            },
        )
    })
}
