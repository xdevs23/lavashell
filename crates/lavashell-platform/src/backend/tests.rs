// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use lavashell_draw::GlyphPositioning;
use lavashell_renderer::create_unregistered_fonts;
use lavashell_renderer::text::TextConfiguration;

#[test]
fn a_painter_of_a_setup_shapes_text_as_its_setup_says() -> Result<(), lavashell_renderer::Error> {
    let text = TextConfiguration {
        positioning: GlyphPositioning::WholePixel,
    };
    let setup = RendererSetup {
        fonts: create_unregistered_fonts(lavashell_renderer::SystemFonts::default()),
        text,
        frame_timing: FrameTiming::Off,
        damage: DamageMode::Tracked,
        packet_caching: PacketCaching::Disabled,
        cache_directory: None,
    };
    let mut registered = Store::default();
    lavashell_renderer::register::register(&mut registered);
    assert_eq!(setup.painter(&registered)?.text_configuration(), text);
    Ok(())
}
