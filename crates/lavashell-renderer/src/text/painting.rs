// SPDX-License-Identifier: GPL-3.0-only
use super::{Shaper, TextConfiguration, WeightRendering};
use crate::failure::Failures;
use lavashell_core::prelude::{Dp, Rect, TextStyle};
use lavashell_core::protected_text::PrivateText;
use lavashell_core::surface::SurfaceId;
use lavashell_draw::{GlyphMaskKind, GlyphPositioning, PositiveScalar};
use lavashell_draw_text::{GlyphFaces, Paragraph, ParagraphGlyphs, TextError};
use std::cell::RefCell;
use std::sync::Arc;

pub(crate) struct TextPainting {
    shaper: RefCell<Shaper>,
    faces: Arc<GlyphFaces>,
    configuration: TextConfiguration,
}

pub(crate) struct PlacedRun {
    pub glyphs: ParagraphGlyphs,
    pub origin: [Dp; 2],
    pub pixels_per_dp: PositiveScalar,
}

#[derive(Clone, Copy)]
pub(crate) struct RunRequest {
    pub surface: SurfaceId,
    pub rect: Rect,
    pub pixels_per_dp: PositiveScalar,
    pub kind: GlyphMaskKind,
    pub positioning: GlyphPositioning,
}

impl TextPainting {
    pub fn new(
        fonts: &crate::Fonts,
        failures: Failures,
        configuration: TextConfiguration,
    ) -> Result<Self, crate::Error> {
        Ok(Self {
            shaper: RefCell::new(Shaper::recording_into(fonts, failures)?),
            faces: Arc::default(),
            configuration,
        })
    }

    pub const fn configuration(&self) -> TextConfiguration {
        self.configuration
    }

    pub fn configure(&mut self, configuration: TextConfiguration) -> bool {
        let changed = self.configuration != configuration;
        self.configuration = configuration;
        changed
    }

    pub fn start_frame(&self, surface: SurfaceId) {
        self.shaper.borrow_mut().start_frame(surface);
        self.faces.start_frame();
    }

    pub fn forget_surface(&mut self, surface: SurfaceId) {
        self.shaper.get_mut().forget_surface(surface);
    }

    pub fn rendering_showing_weight(&self, style: &TextStyle<Dp>) -> WeightRendering {
        self.shaper.borrow().rendering_showing_weight(style)
    }

    pub fn run(
        &self,
        text: &str,
        style: &TextStyle<Dp>,
        request: RunRequest,
    ) -> Result<Option<PlacedRun>, TextError> {
        let mut shaper = self.shaper.borrow_mut();
        (shaper.surface(request.surface))
            .paragraph(text, style, request.rect.width)
            .map(|paragraph| self.placed(paragraph, request))
            .transpose()
    }

    pub fn private_run(
        &self,
        text: &PrivateText,
        style: &TextStyle<Dp>,
        request: RunRequest,
    ) -> Result<Option<PlacedRun>, TextError> {
        let mut shaper = self.shaper.borrow_mut();
        let surface_text = shaper.surface(request.surface);
        text.expose(|value| {
            (surface_text.private_paragraph(value, style, request.rect.width))
                .map(|paragraph| self.placed(&paragraph, request))
                .transpose()
        })
    }

    fn placed(&self, paragraph: &Paragraph, request: RunRequest) -> Result<PlacedRun, TextError> {
        let rect = request.rect;
        let centring = ((rect.height - Dp::new(paragraph.height().get())) / 2.0).max(Dp::ZERO);
        let glyphs = paragraph.glyphs(
            &self.faces,
            request.pixels_per_dp,
            request.kind,
            request.positioning,
        )?;
        Ok(PlacedRun {
            glyphs,
            origin: [rect.x, rect.y + centring],
            pixels_per_dp: request.pixels_per_dp,
        })
    }
}
