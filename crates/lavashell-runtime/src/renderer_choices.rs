// SPDX-License-Identifier: GPL-3.0-only
use lavashell_platform::{PainterSetup, RendererSetup};
use lavashell_renderer::{DamageMode, Error, Fonts, FrameTiming, SystemFonts};

pub(crate) type FontRegistration = Box<dyn FnOnce(Fonts) -> Result<Fonts, Error> + Send>;

pub(crate) struct RendererChoices {
    pub painter: Option<PainterSetup>,
    pub frame_timing: FrameTiming,
    pub damage: DamageMode,
    pub register_fonts: FontRegistration,
}

impl RendererChoices {
    pub fn new() -> Self {
        Self {
            painter: None,
            frame_timing: FrameTiming::Off,
            damage: DamageMode::Tracked,
            register_fonts: Box::new(Ok),
        }
    }

    pub fn into_setup(self, system_fonts: SystemFonts) -> Result<RendererSetup, Error> {
        Ok(RendererSetup {
            fonts: (self.register_fonts)(Fonts::new(system_fonts))?,
            painter: self.painter,
            frame_timing: self.frame_timing,
            damage: self.damage,
        })
    }
}
