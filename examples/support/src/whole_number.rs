// SPDX-License-Identifier: GPL-3.0-only
#[must_use]
pub fn whole_number_at_or_above(value: f64) -> Option<u32> {
    (value <= f64::from(u32::MAX)).then(|| {
        let (mut low, mut high) = (0, u32::MAX);
        while low < high {
            let middle = low + (high - low) / 2;
            if f64::from(middle) >= value {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        low
    })
}

#[cfg(test)]
mod tests;
