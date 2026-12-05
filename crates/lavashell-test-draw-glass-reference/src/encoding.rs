// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw::{CornerRadii, CornerRadius, DrawError, PixelRect, RoundedBox, RoundedRect};
use lavashell_draw_glass::EncodedBox;

pub(crate) fn decoded_box(encoded: EncodedBox) -> Result<RoundedBox, DrawError> {
    let ([x, y], [width, height]) = (encoded.origin.map(f64::from), encoded.size.map(f64::from));
    let [top_left, top_right, bottom_right, bottom_left] = encoded
        .radii
        .map(|radius| CornerRadius::circular(f64::from(radius)));
    RoundedBox::of(&RoundedRect::new(
        PixelRect::from_origin_size(x, y, width, height)?,
        CornerRadii::new(top_left?, top_right?, bottom_right?, bottom_left?),
    ))
}
