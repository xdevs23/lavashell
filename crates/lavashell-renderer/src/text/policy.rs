// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{GlyphMaskKind, GlyphPositioning};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextAntialiasing {
    Aliased,
    Grayscale,
    Subpixel,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PixelGeometry {
    #[default]
    None,
    Rgb,
    Bgr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DestinationOpacity {
    #[default]
    MaybeTranslucent,
    Opaque,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScopeTarget {
    OwnLayer,
    Destination,
}

impl DestinationOpacity {
    pub(crate) const fn inside_scope(self, target: ScopeTarget) -> Self {
        match target {
            ScopeTarget::OwnLayer => Self::MaybeTranslucent,
            ScopeTarget::Destination => self,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextDestination {
    pub opacity: DestinationOpacity,
    pub geometry: PixelGeometry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextRendering {
    pub positioning: GlyphPositioning,
    pub antialiasing: TextAntialiasing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextConfiguration {
    pub rendering: TextRendering,
    pub destination: TextDestination,
}

impl PixelGeometry {
    const fn subpixel_mask(self) -> Option<GlyphMaskKind> {
        match self {
            Self::None => None,
            Self::Rgb => Some(GlyphMaskKind::SubpixelRgb),
            Self::Bgr => Some(GlyphMaskKind::SubpixelBgr),
        }
    }
}

impl TextConfiguration {
    pub(crate) fn mask_kind(self, below: DestinationOpacity) -> GlyphMaskKind {
        let subpixel_shows = [below, self.destination.opacity] == [DestinationOpacity::Opaque; 2];
        match self.rendering.antialiasing {
            TextAntialiasing::Aliased => GlyphMaskKind::Aliased,
            TextAntialiasing::Grayscale => GlyphMaskKind::Grayscale,
            TextAntialiasing::Subpixel => (self.destination.geometry.subpixel_mask())
                .filter(|_| subpixel_shows)
                .unwrap_or(GlyphMaskKind::Grayscale),
        }
    }
}

#[cfg(test)]
mod tests;
