// SPDX-License-Identifier: GPL-3.0-only
use super::TracedOutlines;
use crate::bridge::BridgeError;
use lavashell_core::prelude::*;
use lavashell_draw::PositiveScalar;
use std::cell::Cell;
use std::sync::Arc;

#[test]
fn a_shape_traced_again_at_the_same_pixel_size_reuses_its_outline() -> Result<(), BridgeError> {
    let outlines = TracedOutlines::default();
    let traces = Cell::new(0);
    let trace = || {
        traces.set(traces.get() + 1);
        Ok(None)
    };
    let card = Shape::rounded(Rect::new(0.dp(), 0.dp(), 40.dp(), 20.dp()), 8.dp());
    let other = Shape::rounded(Rect::new(4.dp(), 0.dp(), 40.dp(), 20.dp()), 8.dp());
    let (pixel, finer) = (PositiveScalar::new(1.0)?, PositiveScalar::new(0.5)?);
    let first = outlines.outline_of(&card, pixel, trace)?;
    let again = outlines.outline_of(&card, pixel, trace)?;
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(traces.get(), 1);
    let _finer = outlines.outline_of(&card, finer, trace)?;
    let _other = outlines.outline_of(&other, pixel, trace)?;
    assert_eq!(traces.get(), 3);
    Ok(())
}
