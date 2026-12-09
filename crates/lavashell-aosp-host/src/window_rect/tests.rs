// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::tests::TestError;
use lavashell_core::geometry::{PixelScale, PixelSize, Size, Viewport};
use lavashell_core::units::{Density, Dp, DpExt};
use lavashell_test_fixtures::issued_surface_id;

#[test]
fn a_rect_in_the_surface_maps_to_the_window_pixels_that_show_it() -> Result<(), TestError> {
    let viewport = Viewport::new(Size::new(400.dp(), 300.dp()), Density::from_dpi(320.0)?);
    let shown = ShownSurface {
        id: issued_surface_id(1)?,
        scaled_viewport: ScaledViewport {
            viewport,
            scale: PixelScale::filling(viewport, PixelSize::new(1600, 600))?,
        },
    };
    let caret = Rect::new(Dp::new(10.0), Dp::new(20.0), Dp::new(2.0), Dp::new(30.0));
    let expected = WindowRect {
        left: Px::new(40.0),
        top: Px::new(40.0),
        right: Px::new(48.0),
        bottom: Px::new(100.0),
    };
    assert_eq!(shown.window_rect(caret), expected);
    Ok(())
}
