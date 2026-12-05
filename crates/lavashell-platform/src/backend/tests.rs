// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_core::prelude::{Color, Dp, DrawCommand, Rect, Sp, TextStyle};
use lavashell_core::scene::Affine;
use lavashell_core::scene::tree::ApplyError;
use lavashell_draw::{
    CanvasBackend, DrawError, ExecutionPlan, GlyphPositioning, OutputColorSpace, PixelExtent,
    ProgramLayer, ProgramRegisteredTwice, WorkingPixel,
};
use lavashell_draw_reference::{HostTarget, ReferenceBackend, ReferencePrecision};
use lavashell_ids::IdsExhausted;
use lavashell_renderer::{
    FontRegistrationError, StreamFrames, SurfaceFrame, SystemFonts, create_unregistered_fonts,
};
use lavashell_test_fixtures::{issued_surface_id, tree_with_leaf};
use std::time::Duration;

const TEST_FONT: &str = "LAVASHELL_TEST_FONT";
const PROBE_FAMILY: &str = "probe";
const WHOLE_PIXELS: TextConfiguration = TextConfiguration {
    positioning: GlyphPositioning::WholePixel,
};

#[derive(Debug, thiserror::Error)]
enum TestError {
    #[error("the environment variable {0} names no test font")]
    UnsetVariable(&'static str),
    #[error(transparent)]
    RegisterFont(#[from] FontRegistrationError),
    #[error(transparent)]
    Renderer(#[from] lavashell_renderer::Error),
    #[error(transparent)]
    Scene(#[from] ApplyError),
    #[error(transparent)]
    SurfaceIds(#[from] IdsExhausted),
    #[error(transparent)]
    Draw(#[from] DrawError),
    #[error(transparent)]
    Programs(#[from] ProgramRegisteredTwice),
}

fn test_fonts() -> Result<Fonts, TestError> {
    let font = std::env::var_os(TEST_FONT).ok_or(TestError::UnsetVariable(TEST_FONT))?;
    Ok(create_unregistered_fonts(SystemFonts::default()).file(PROBE_FAMILY, font)?)
}

fn registered() -> Store {
    let mut registered = Store::default();
    lavashell_renderer::register::register(&mut registered);
    registered
}

fn pixels_of_text_at(
    painter: &mut Painter,
    registered: &Store,
    x: f64,
) -> Result<Vec<WorkingPixel>, TestError> {
    let style = TextStyle::new(PROBE_FAMILY, Sp::new(20.0), Color::WHITE).resolve_unscaled();
    let tree = tree_with_leaf([DrawCommand::Text {
        text: "HH".to_owned(),
        rect: Rect::new(Dp::new(x), Dp::new(2.0), Dp::new(70.0), Dp::new(30.0)),
        style: style.into(),
    }])?;
    let extent = PixelExtent::new(80, 40)?;
    let whole_surface = Rect::new(Dp::new(0.0), Dp::new(0.0), Dp::new(80.0), Dp::new(40.0));
    let snapshot = tree.snapshot();
    let mut plan = ExecutionPlan::empty(extent);
    painter.paint_surface(
        SurfaceFrame {
            surface: issued_surface_id(0)?,
            tree: snapshot.at(Duration::ZERO),
            extent,
            dp_to_output: Affine::IDENTITY,
            damage: Some(whole_surface),
            clear: Color::TRANSPARENT,
            outline: None,
            scene: None,
            streams: &StreamFrames::default(),
            sequence: 1,
        },
        &mut plan,
    )?;
    let programs = ProgramLayer::registered_in(registered)?;
    let mut target = HostTarget::new(extent, OutputColorSpace::WorkingRgba16F);
    let _completed_frame_is_not_needed =
        ReferenceBackend::with_programs(ReferencePrecision::ExactF64, programs)
            .execute_plan(&mut target, &plan)?;
    Ok(target.working().pixels().to_vec())
}

#[test]
fn a_painter_of_a_setup_positions_glyphs_as_its_setup_says() -> Result<(), TestError> {
    let registered = registered();
    let setup = RendererSetup {
        fonts: test_fonts()?,
        text: WHOLE_PIXELS,
        frame_timing: FrameTiming::Off,
        damage: DamageMode::Tracked,
        packet_caching: PacketCaching::Disabled,
        cache_directory: None,
    };
    let quarter_apart = |painter: &mut Painter| -> Result<[Vec<WorkingPixel>; 2], TestError> {
        Ok([
            pixels_of_text_at(painter, &registered, 4.0)?,
            pixels_of_text_at(painter, &registered, 4.25)?,
        ])
    };
    let [on_the_grid, off_the_grid] = quarter_apart(&mut setup.painter(&registered)?)?;
    assert_eq!(on_the_grid, off_the_grid);
    let mut quarter_pixel =
        Painter::new(&registered, &setup.fonts, TextConfiguration::QUARTER_PIXEL)?;
    let [on_the_grid, off_the_grid] = quarter_apart(&mut quarter_pixel)?;
    assert_ne!(on_the_grid, off_the_grid);
    Ok(())
}
