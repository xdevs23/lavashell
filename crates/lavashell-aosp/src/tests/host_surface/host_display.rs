// SPDX-License-Identifier: GPL-3.0-only
use super::{
    Host, Sent, added, create, display, displayed, first_surface, laid_out, showing, shown,
    touch_down, touched, two_pixels_per_dp, updated, window,
};
use crate::JavaObjectError;
use crate::input::MotionEvent;
use crate::output::{DisplayReading, HostDisplay};
use crate::platform::{DisplaySurface, SIDE, TestError};
use crate::tests::motion::{down, finger};
use lavashell_core::prelude::{Density, PixelScale, PxExt};
use lavashell_core::units::RefreshRate;
use lavashell_platform::{SurfaceEvent, SurfaceRequest};
use std::time::Duration;

fn reading(density_dpi: f64, refresh_rate_hz: f64) -> DisplayReading {
    DisplayReading {
        width: 1080.px(),
        height: 2400.px(),
        density_dpi,
        refresh_rate: RefreshRate::from_hertz(refresh_rate_hz),
    }
}

#[test]
fn a_display_reading_converts_the_dpi_and_the_refresh_rate() -> Result<(), TestError> {
    let converted = HostDisplay {
        width: 1080.px(),
        height: 2400.px(),
        density: Density::from_dpi(320.0)?,
        refresh: Some(Duration::from_millis(20)),
    };
    assert_eq!(HostDisplay::try_from(reading(320.0, 50.0))?, converted);
    Ok(())
}

#[test]
fn a_display_reading_without_a_positive_dpi_fails() {
    for density_dpi in [0.0, -160.0, f64::NAN] {
        let converted = HostDisplay::try_from(reading(density_dpi, 60.0));
        assert!(matches!(converted, Err(JavaObjectError::ConvertDensity(_))));
    }
}

#[test]
fn a_display_report_adds_the_output_once_and_updates_it_after() -> Result<(), TestError> {
    let mut host = Host::new(display(two_pixels_per_dp()?));
    assert_eq!(host.sent()?, added(SIDE / 2));
    host.display_changed(display(Density::ONE))?;
    assert_eq!(host.sent()?, updated(SIDE));
    Ok(())
}

#[test]
fn a_surface_is_shown_at_the_density_of_the_display() -> Result<(), TestError> {
    let mut host = displayed(display(two_pixels_per_dp()?))?;
    host.execute(create(first_surface()?))?;
    host.created(window(&DisplaySurface::new(SIDE, SIDE)))?;
    let square = laid_out(first_surface()?, PixelScale::SQUARE, SIDE / 2, SIDE / 2);
    let shown = showing(first_surface()?, two_pixels_per_dp()?, square);
    assert_eq!(host.sent()?, shown);
    Ok(())
}

#[test]
fn a_density_change_converts_the_size_and_touches_of_the_surface() -> Result<(), TestError> {
    let mut host = shown()?;
    host.display_changed(display(two_pixels_per_dp()?))?;
    host.motion(MotionEvent::touch(0, down(0, finger(0, 8.0, 4.0))))?;
    let mut reported = Vec::from(updated(SIDE / 2));
    reported.push(Sent::Surface(
        first_surface()?,
        SurfaceEvent::DensityChanged(two_pixels_per_dp()?),
    ));
    reported.extend(laid_out(
        first_surface()?,
        PixelScale::SQUARE,
        SIDE / 2,
        SIDE / 2,
    ));
    reported.push(touch_down(touched(4.0, 2.0))?);
    assert_eq!(host.sent()?, reported);
    Ok(())
}

#[test]
fn a_display_change_reaches_only_a_shown_surface_at_another_density() -> Result<(), TestError> {
    let mut same = shown()?;
    same.display_changed(display(Density::ONE))?;
    assert_eq!(same.sent()?, updated(SIDE));

    let mut requested = displayed(display(Density::ONE))?;
    requested.execute(create(first_surface()?))?;
    requested.display_changed(display(two_pixels_per_dp()?))?;
    assert_eq!(requested.sent()?, updated(SIDE / 2));

    let mut closing = shown()?;
    closing.execute(SurfaceRequest::Destroy(first_surface()?))?;
    let _detached = closing.sent()?;
    closing.display_changed(display(two_pixels_per_dp()?))?;
    assert_eq!(closing.sent()?, updated(SIDE / 2));
    Ok(())
}
