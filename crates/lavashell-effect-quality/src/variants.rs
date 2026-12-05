// SPDX-License-Identifier: GPL-3.0-only
pub use lavashell_core::effects::EffectId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VariantQuality(pub u32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OfferedVariant<Variant> {
    pub variant: Variant,
    pub quality: VariantQuality,
}

impl<Variant> OfferedVariant<Variant> {
    pub fn most_preferred(offered: impl IntoIterator<Item = Self>) -> Option<Variant> {
        (offered.into_iter())
            .reduce(|best, next| {
                if next.quality > best.quality {
                    next
                } else {
                    best
                }
            })
            .map(|preferred| preferred.variant)
    }
}

#[cfg(test)]
mod tests;
