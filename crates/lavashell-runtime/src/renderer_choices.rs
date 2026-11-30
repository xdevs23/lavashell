// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::GlyphPositioning;
use lavashell_platform::{PainterSetup, PipelineCacheFile, RendererSetup};
use lavashell_renderer::text::{
    DestinationOpacity, PixelGeometry, TextAntialiasing, TextConfiguration, TextDestination,
    TextRendering,
};
use lavashell_renderer::{DamageMode, Error, Fonts, FrameTiming, SystemFonts};

pub(crate) type FontRegistration = Box<dyn FnOnce(Fonts) -> Result<Fonts, Error> + Send>;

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
    pub painter: Option<PainterSetup>,
    pub frame_timing: FrameTiming,
    pub damage: DamageMode,
    pub pipeline_cache: Option<PipelineCacheFile>,
    pub register_fonts: FontRegistration,
}

impl RendererChoices {
    pub fn new() -> Self {
        Self {
            text: GRAYSCALE_TEXT_AT_FRACTIONAL_POSITIONS,
            painter: None,
            frame_timing: FrameTiming::Off,
            damage: DamageMode::Tracked,
            pipeline_cache: PipelineCacheFile::in_user_cache(),
            register_fonts: Box::new(Ok),
        }
    }

    pub fn into_setup(self, system_fonts: SystemFonts) -> Result<RendererSetup, Error> {
        Ok(RendererSetup {
            fonts: (self.register_fonts)(Fonts::new(system_fonts))?,
            text: self.text,
            painter: self.painter,
            frame_timing: self.frame_timing,
            damage: self.damage,
            pipeline_cache: self.pipeline_cache,
        })
    }
}
