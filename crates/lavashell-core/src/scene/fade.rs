// SPDX-License-Identifier: GPL-3.0-only

#[must_use]
pub fn fade_of_opacity(opacity: f64) -> Option<f64> {
    match opacity {
        opacity if !opacity.is_finite() => Some(opacity),
        opacity => (opacity < 1.0).then(|| opacity.max(0.0)),
    }
}
