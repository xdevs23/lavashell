// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]
use lavashell_core::prelude::*;
use lavashell_core::scene::tree::SceneTree;
use lavashell_core::surface::SurfaceId;
use lavashell_core::units::{NonNegative, NonNegativeDp};
use lavashell_draw::{
    CanvasBackend, ExecutionPlan, HostTarget, OutputColorSpace, PixelExtent, ReadbackRequest,
};
use lavashell_draw_reference::{ReferenceBackend, ReferencePrecision};
use lavashell_renderer::test_error::TestError;
use lavashell_renderer::test_font::no_system_fonts;
use lavashell_renderer::test_pixels::{assert_near, premultiplied};
use lavashell_renderer::test_programs::{DIMMED, filtered_card, register_dim_filter};
use lavashell_renderer::test_scenes::{CARD, card_and_light_halves, pane};
use lavashell_renderer::test_surfaces::grayscale_text;
use lavashell_renderer::{Painter, StreamFrames, SurfaceFrame};
use lavashell_store::Store;
use std::time::Duration;

fn painted(
    register: impl FnOnce(&mut Store),
    commands: Vec<DrawCommand>,
) -> Result<HostTarget, TestError> {
    let mut registered = Store::default();
    lavashell_renderer::register::register(&mut registered);
    register(&mut registered);
    let mut painter = Painter::new(&registered, &no_system_fonts(), grayscale_text())?;
    let extent = PixelExtent::new(40, 30)?;
    let tree = SceneTree::with_leaf(commands)?;
    let frame = SurfaceFrame {
        surface: SurfaceId::numbered(1),
        tree: tree.at(Duration::ZERO),
        extent,
        dp_to_output: Affine::IDENTITY,
        damage: Some(Rect::new(Dp::ZERO, Dp::ZERO, 40.dp(), 30.dp())),
        clear: Color::TRANSPARENT,
        outline: None,
        scene: None,
        streams: &StreamFrames::default(),
        sequence: 1,
    };
    let mut plan = ExecutionPlan::empty(extent);
    painter.paint_surface(frame, &mut plan)?;
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _completed_frame_is_not_needed = ReferenceBackend::new(ReferencePrecision::ExactF64)
        .execute_plan(&mut target, &plan, ReadbackRequest::None)?;
    Ok(target)
}

#[test]
fn a_card_covers_its_whole_pixels_and_half_of_the_pixels_its_edge_halves() -> Result<(), TestError>
{
    let card = DrawCommand::Fill {
        shape: Rect::new(4.dp(), 4.dp(), Dp::new(10.5), 6.dp()).into(),
        brush: CARD.into(),
    };
    let target = painted(|_| {}, vec![card])?;
    let pixel = |x, y| target.working().pixel(x, y);
    assert_near(pixel(5, 5), premultiplied(CARD, 1.0)?);
    assert_near(pixel(14, 5), premultiplied(CARD, 0.5)?);
    assert_near(pixel(15, 5), premultiplied(CARD, 0.0)?);
    assert_near(pixel(5, 3), premultiplied(CARD, 0.0)?);
    Ok(())
}

#[test]
fn glass_without_its_lens_registered_draws_its_blur() -> Result<(), TestError> {
    let glass = Glass {
        refraction: NonNegativeDp::try_new(20.dp())?,
        dispersion: NonNegativeDp::ZERO,
        rim: NonNegative::try_new(0.0)?,
    };
    let under = |effect| {
        let mut commands = card_and_light_halves();
        commands.push(pane(effect));
        commands
    };
    let unregistered = painted(|_| {}, under(Backdrop::glass(2.dp(), glass)?))?;
    let blurred = painted(|_| {}, under(Backdrop::blur(2.dp())?))?;
    assert_eq!(unregistered.working().pixels(), blurred.working().pixels());
    Ok(())
}

#[test]
fn a_layer_whose_source_filter_program_is_not_registered_is_left_out() -> Result<(), TestError> {
    let target = painted(register_dim_filter, filtered_card(DIMMED))?;
    assert_near(
        target.working().pixel(6, 6),
        premultiplied(Color::WHITE, 0.0)?,
    );
    Ok(())
}
