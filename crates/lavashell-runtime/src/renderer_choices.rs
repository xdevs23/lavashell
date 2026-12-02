// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::GlyphPositioning;
use lavashell_platform::{PipelineCacheFile, RendererSetup};
use lavashell_renderer::text::{
    DestinationOpacity, PixelGeometry, TextAntialiasing, TextConfiguration, TextDestination,
    TextRendering,
};
use lavashell_renderer::{
    DamageMode, FontRegistrationError, Fonts, FrameTiming, PacketCaching, SystemFonts,
    create_unregistered_fonts,
};

pub(crate) type FontRegistration =
    Box<dyn FnOnce(Fonts) -> Result<Fonts, FontRegistrationError> + Send>;

const GRAYSCALE_TEXT_AT_FRACTIONAL_POSITIONS: TextConfiguration = TextConfiguration {
    rendering: TextRendering {
        positioning: GlyphPositioning::QuarterPixel,
        antialiasing: TextAntialiasing::Grayscale,
    },
    destination: TextDestination {
        opacity: DestinationOpacity::MaybeTranslucent,
        geometry: PixelGeometry::None,
    },
};

pub(crate) struct RendererChoices {
    pub text: TextConfiguration,
    pub frame_timing: FrameTiming,
    pub damage: DamageMode,
    pub packet_caching: PacketCaching,
    pub register_fonts: FontRegistration,
}

impl RendererChoices {
    pub fn new() -> Self {
        Self {
            text: GRAYSCALE_TEXT_AT_FRACTIONAL_POSITIONS,
            frame_timing: FrameTiming::Off,
            damage: DamageMode::Tracked,
            packet_caching: PacketCaching::Enabled,
            register_fonts: Box::new(Ok),
        }
    }

    pub fn into_setup(
        self,
        system_fonts: SystemFonts,
        pipeline_cache: Option<PipelineCacheFile>,
    ) -> Result<RendererSetup, FontRegistrationError> {
        Ok(RendererSetup {
            fonts: (self.register_fonts)(create_unregistered_fonts(system_fonts))?,
            text: self.text,
            frame_timing: self.frame_timing,
            damage: self.damage,
            packet_caching: self.packet_caching,
            pipeline_cache,
        })
    }
}
