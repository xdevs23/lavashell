// SPDX-License-Identifier: GPL-3.0-only
use super::*;

use DestinationOpacity::{MaybeTranslucent, Opaque};

fn configuration(
    antialiasing: TextAntialiasing,
    opacity: DestinationOpacity,
    geometry: PixelGeometry,
) -> TextConfiguration {
    TextConfiguration {
        rendering: TextRendering {
            positioning: GlyphPositioning::QuarterPixel,
            antialiasing,
        },
        destination: TextDestination { opacity, geometry },
    }
}

#[test]
fn subpixel_text_over_a_proven_opaque_destination_takes_the_mask_of_its_pixel_geometry() {
    let subpixel = |geometry| configuration(TextAntialiasing::Subpixel, Opaque, geometry);
    assert_eq!(
        subpixel(PixelGeometry::Rgb).mask_kind(Opaque),
        GlyphMaskKind::SubpixelRgb
    );
    assert_eq!(
        subpixel(PixelGeometry::Bgr).mask_kind(Opaque),
        GlyphMaskKind::SubpixelBgr
    );
}

#[test]
fn aliased_text_takes_an_aliased_mask_over_any_destination() {
    for (opaque, geometry) in [
        (Opaque, PixelGeometry::Rgb),
        (MaybeTranslucent, PixelGeometry::None),
    ] {
        let configured = configuration(TextAntialiasing::Aliased, opaque, geometry);
        assert_eq!(configured.mask_kind(Opaque), GlyphMaskKind::Aliased);
    }
}

#[test]
fn antialiased_text_draws_grayscale_unless_subpixel_is_asked_for_over_a_proven_opaque_destination()
{
    let cases = [
        (
            TextAntialiasing::Grayscale,
            Opaque,
            PixelGeometry::Rgb,
            Opaque,
        ),
        (
            TextAntialiasing::Subpixel,
            MaybeTranslucent,
            PixelGeometry::Rgb,
            Opaque,
        ),
        (
            TextAntialiasing::Subpixel,
            Opaque,
            PixelGeometry::None,
            Opaque,
        ),
        (
            TextAntialiasing::Subpixel,
            Opaque,
            PixelGeometry::Rgb,
            MaybeTranslucent,
        ),
    ];
    for (antialiasing, opacity, geometry, below) in cases {
        let configured = configuration(antialiasing, opacity, geometry);
        assert_eq!(configured.mask_kind(below), GlyphMaskKind::Grayscale);
    }
}
