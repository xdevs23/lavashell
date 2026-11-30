// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::GlyphPositioning;
use lavashell_renderer::test_surfaces::grayscale_text;
use lavashell_renderer::text::{TextAntialiasing, TextDestination, TextRendering};

#[test]
fn a_painter_of_a_setup_shapes_text_as_its_setup_says() -> Result<(), lavashell_renderer::Error> {
    let rendering = TextRendering {
        positioning: GlyphPositioning::QuarterPixel,
        antialiasing: TextAntialiasing::Aliased,
    };
    let setup = RendererSetup {
        fonts: Fonts::new(lavashell_renderer::SystemFonts::default()),
        text: grayscale_text(),
        painter: Some(Box::new(move |painter: &mut Painter| {
            painter.set_text_rendering(rendering, TextDestination::default());
        })),
        frame_timing: FrameTiming::Off,
        damage: DamageMode::Tracked,
        pipeline_cache: None,
    };
    let mut registered = Store::default();
    lavashell_renderer::register::register(&mut registered);
    assert_eq!(setup.painter(&registered)?.text_rendering(), rendering);
    Ok(())
}
