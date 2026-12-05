// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::GlyphPositioning;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextConfiguration {
    pub positioning: GlyphPositioning,
}

impl TextConfiguration {
    pub const QUARTER_PIXEL: Self = Self {
        positioning: GlyphPositioning::QuarterPixel,
    };
}
