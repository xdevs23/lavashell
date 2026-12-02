// SPDX-License-Identifier: GPL-3.0-only
use super::{circular, elliptical, inside_local, shape};
use crate::DrawError;
use crate::geometry::{AffineTransform, CornerRadii, PixelRect};

const SAMPLES_ACROSS_A_BAND: u32 = 16;

fn mixed_radii() -> Result<CornerRadii, DrawError> {
    elliptical([(30.0, 12.5), (0.0, 0.0), (8.25, 40.0), (19.5, 19.5)])
}

fn sample_band(band: PixelRect) -> impl Iterator<Item = (f64, f64)> {
    let share = |step: u32| f64::from(step) / f64::from(SAMPLES_ACROSS_A_BAND);
    (0..=SAMPLES_ACROSS_A_BAND).flat_map(move |row| {
        (0..=SAMPLES_ACROSS_A_BAND).map(move |column| {
            (
                band.min_x() + share(column) * band.width(),
                band.min_y() + share(row) * band.height(),
            )
        })
    })
}

#[test]
fn the_inscribed_bands_run_between_the_corners_along_each_axis() -> Result<(), DrawError> {
    let shape = shape(
        [10.0, 12.0, 150.0, 112.0],
        mixed_radii()?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(
        shape.inscribed_bands()?,
        [
            Some(PixelRect::from_edges(10.0, 24.5, 150.0, 72.0)?),
            Some(PixelRect::from_edges(40.0, 12.0, 141.75, 112.0)?),
        ]
    );
    Ok(())
}

#[test]
fn every_point_of_an_inscribed_band_lies_inside_the_shape() -> Result<(), DrawError> {
    let transforms = [
        AffineTransform::IDENTITY,
        AffineTransform::translation(300.0, 4.0)?.concat(AffineTransform::scale(-2.0, 0.5)?)?,
        AffineTransform::translation(8.0, 260.0)?.concat(AffineTransform::scale(0.25, -1.0)?)?,
    ];
    let radii = [
        mixed_radii()?,
        circular([50.0, 50.0, 50.0, 50.0])?,
        elliptical([(4.0, 70.0), (2.0, 1.0), (24.0, 70.0), (0.0, 0.0)])?,
    ];
    for transform in transforms {
        let inverse = transform.inverse()?;
        for radii in radii {
            let shape = shape([10.0, 12.0, 150.0, 112.0], radii, transform)?;
            for band in shape.inscribed_bands()?.into_iter().flatten() {
                for (x, y) in sample_band(band) {
                    let local = inverse.apply(x, y);
                    assert!(inside_local(&shape, local), "{band:?}: {local:?}");
                }
            }
        }
    }
    Ok(())
}

#[test]
fn bands_whose_corners_meet_are_left_out() -> Result<(), DrawError> {
    let pill = shape(
        [0.0, 0.0, 120.0, 40.0],
        circular([20.0, 20.0, 20.0, 20.0])?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(
        pill.inscribed_bands()?,
        [None, Some(PixelRect::from_edges(20.0, 0.0, 100.0, 40.0)?)]
    );
    Ok(())
}

#[test]
fn a_turned_shape_has_no_inscribed_band() -> Result<(), DrawError> {
    let turned = shape(
        [10.0, 12.0, 150.0, 112.0],
        mixed_radii()?,
        AffineTransform::rotation(0.3)?,
    )?;
    assert_eq!(turned.inscribed_bands()?, [None, None]);
    Ok(())
}

#[test]
fn radii_scaled_down_to_fit_the_rect_bound_the_bands() -> Result<(), DrawError> {
    let shape = shape(
        [10.0, 12.0, 150.0, 112.0],
        circular([80.0, 80.0, 80.0, 80.0])?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(
        shape.inscribed_bands()?,
        [None, Some(PixelRect::from_edges(60.0, 12.0, 100.0, 112.0)?)]
    );
    Ok(())
}

#[test]
fn a_corner_with_one_zero_radius_is_sharp() -> Result<(), DrawError> {
    let shape = shape(
        [10.0, 12.0, 150.0, 112.0],
        elliptical([(30.0, 0.0), (10.0, 10.0), (10.0, 10.0), (10.0, 10.0)])?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(
        shape.inscribed_bands()?,
        [
            Some(PixelRect::from_edges(10.0, 22.0, 150.0, 102.0)?),
            Some(PixelRect::from_edges(20.0, 12.0, 140.0, 112.0)?),
        ]
    );
    Ok(())
}

#[test]
fn a_sharp_rect_is_one_band() -> Result<(), DrawError> {
    let sharp = shape(
        [10.0, 12.0, 150.0, 112.0],
        circular([0.0, 0.0, 0.0, 0.0])?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(
        sharp.inscribed_bands()?,
        [Some(PixelRect::from_edges(10.0, 12.0, 150.0, 112.0)?), None]
    );
    Ok(())
}

#[test]
fn a_rect_without_area_has_no_inscribed_band() -> Result<(), DrawError> {
    let flat = shape(
        [10.0, 12.0, 10.0, 112.0],
        circular([6.0, 6.0, 6.0, 6.0])?,
        AffineTransform::IDENTITY,
    )?;
    assert_eq!(flat.inscribed_bands()?, [None, None]);
    Ok(())
}
