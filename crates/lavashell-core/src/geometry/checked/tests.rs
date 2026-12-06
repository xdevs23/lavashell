// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::test_error::TestResult;
use crate::units::{Dp, DpExt};

const NOT_FINITE: [f64; 3] = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY];

#[test]
fn checked_geometry_gives_back_the_value_it_was_made_from() -> TestResult {
    let size = Size::new(3.dp(), 0.dp());
    let rect = Rect::new(-4.dp(), 2.5.dp(), 8.dp(), 6.dp());
    let insets = Insets {
        top: 24.dp(),
        ..Insets::default()
    };
    assert_eq!(NonNegativeSize::try_new(size)?.get(), size);
    assert_eq!(FiniteRect::try_new(rect)?.get(), rect);
    assert_eq!(NonNegativeInsets::try_new(insets)?.get(), insets);
    Ok(())
}

#[test]
fn a_size_that_is_negative_or_not_finite_is_refused() {
    for (width, error) in [(-1.0, NumberError::Negative)]
        .into_iter()
        .chain(NOT_FINITE.map(|width| (width, NumberError::NotFinite)))
    {
        let size = Size::new(Dp::new(width), 1.dp());
        assert_eq!(NonNegativeSize::try_new(size), Err(error));
        let rect = Rect::new(0.dp(), 0.dp(), 1.dp(), Dp::new(width));
        assert_eq!(FiniteRect::try_new(rect), Err(error));
    }
}

#[test]
fn a_rect_whose_origin_is_not_finite_is_refused_while_a_negative_origin_is_kept() -> TestResult {
    for x in NOT_FINITE {
        let rect = Rect::new(Dp::new(x), 0.dp(), 1.dp(), 1.dp());
        assert_eq!(FiniteRect::try_new(rect), Err(NumberError::NotFinite));
    }
    let left_of_origin = Rect::new(-5.dp(), -5.dp(), 1.dp(), 1.dp());
    assert_eq!(FiniteRect::try_new(left_of_origin)?.get(), left_of_origin);
    Ok(())
}

#[test]
fn a_rect_whose_far_edge_overflows_is_refused() {
    let far = Dp::new(f64::MAX);
    for rect in [
        Rect::new(far, 0.dp(), far, 1.dp()),
        Rect::new(0.dp(), far, 1.dp(), far),
    ] {
        assert_eq!(FiniteRect::try_new(rect), Err(NumberError::NotFinite));
    }
}

#[test]
fn insets_that_are_negative_or_not_finite_are_refused() {
    for (left, error) in [
        (-0.5, NumberError::Negative),
        (f64::NAN, NumberError::NotFinite),
    ] {
        let insets = Insets {
            left: Dp::new(left),
            ..Insets::default()
        };
        assert_eq!(NonNegativeInsets::try_new(insets), Err(error));
    }
}

#[cfg(feature = "serde")]
#[test]
fn checked_geometry_and_rects_read_back_and_refuse_bytes_of_unchecked_geometry() -> TestResult {
    let rect = FiniteRect::try_new(Rect::new(-4.dp(), 2.dp(), 8.dp(), 6.dp()))?;
    let bytes = postcard::to_allocvec(&rect)?;
    assert_eq!(postcard::from_bytes::<FiniteRect>(&bytes)?, rect);
    assert_eq!(postcard::to_allocvec(&rect.get())?, bytes);
    assert_eq!(postcard::from_bytes::<Rect>(&bytes)?, rect.get());
    let refused_rects = [
        Rect::new(Dp::new(f64::NAN), 0.dp(), 1.dp(), 1.dp()),
        Rect::new(0.dp(), Dp::new(f64::INFINITY), 1.dp(), 1.dp()),
        Rect::new(0.dp(), 0.dp(), -1.dp(), 1.dp()),
        Rect::new(Dp::new(f64::MAX), 0.dp(), Dp::new(f64::MAX), 1.dp()),
    ];
    for refused in refused_rects {
        let bytes = postcard::to_allocvec(&[refused.x, refused.y, refused.width, refused.height])?;
        assert!(postcard::from_bytes::<FiniteRect>(&bytes).is_err());
        assert!(postcard::from_bytes::<Rect>(&bytes).is_err());
        assert!(postcard::to_allocvec(&refused).is_err());
    }
    let negative_size = postcard::to_allocvec(&Size::new(1.dp(), -1.dp()))?;
    assert!(postcard::from_bytes::<NonNegativeSize>(&negative_size).is_err());
    let infinite_inset = postcard::to_allocvec(&Insets::all(Dp::INFINITY))?;
    assert!(postcard::from_bytes::<NonNegativeInsets>(&infinite_inset).is_err());
    Ok(())
}
