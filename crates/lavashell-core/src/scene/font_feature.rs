// SPDX-License-Identifier: GPL-3.0-only
use std::ops::Deref;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FeatureTag([u8; 4]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("a feature tag holds only characters from U+20 to U+7E")]
pub struct UnprintableFeatureTag;

// https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-feature-settings-prop
const PRINTABLE: std::ops::RangeInclusive<u8> = 0x20..=0x7E;

impl FeatureTag {
    // https://www.w3.org/TR/2026/WD-css-fonts-4-20261112/#font-variant-numeric-prop
    pub const TABULAR_FIGURES: Self = crate::constant!(Self::try_new(*b"tnum"));
    pub const SLASHED_ZERO: Self = crate::constant!(Self::try_new(*b"zero"));

    pub const fn try_new(tag: [u8; 4]) -> Result<Self, UnprintableFeatureTag> {
        let mut index = 0;
        while index < tag.len() {
            if tag[index] < *PRINTABLE.start() || tag[index] > *PRINTABLE.end() {
                return Err(UnprintableFeatureTag);
            }
            index += 1;
        }
        Ok(Self(tag))
    }

    #[must_use]
    pub const fn get(self) -> [u8; 4] {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FontFeature {
    pub tag: FeatureTag,
    pub value: u32,
}

impl FontFeature {
    const ENABLED: u32 = 1;
    const DISABLED: u32 = 0;

    #[must_use]
    pub const fn on(tag: FeatureTag) -> Self {
        Self {
            tag,
            value: Self::ENABLED,
        }
    }

    #[must_use]
    pub const fn off(tag: FeatureTag) -> Self {
        Self {
            tag,
            value: Self::DISABLED,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FontFeatures(Option<Arc<[FontFeature]>>);

impl FromIterator<FontFeature> for FontFeatures {
    fn from_iter<I: IntoIterator<Item = FontFeature>>(features: I) -> Self {
        let features: Vec<_> = features.into_iter().collect();
        Self((!features.is_empty()).then(|| Arc::from(features)))
    }
}

impl<const N: usize> From<[FontFeature; N]> for FontFeatures {
    fn from(features: [FontFeature; N]) -> Self {
        features.into_iter().collect()
    }
}

impl Deref for FontFeatures {
    type Target = [FontFeature];

    fn deref(&self) -> &[FontFeature] {
        self.0.as_deref().unwrap_or_default()
    }
}

#[cfg(feature = "serde")]
crate::encoding::checked_serde!(FeatureTag([u8; 4]));

#[cfg(feature = "serde")]
impl serde::Serialize for FontFeatures {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for FontFeatures {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let features: Vec<FontFeature> = crate::encoding::sequence(deserializer)?;
        Ok(features.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_holds_four_characters_from_space_to_tilde() {
        assert_eq!(
            FeatureTag::try_new(*b"cv01").map(FeatureTag::get),
            Ok(*b"cv01")
        );
        assert_eq!(
            FeatureTag::try_new(*b" ~ ~").map(FeatureTag::get),
            Ok(*b" ~ ~")
        );
        assert_eq!(FeatureTag::try_new(*b"cv\x7f1"), Err(UnprintableFeatureTag));
        assert_eq!(FeatureTag::try_new(*b"cv\x1f1"), Err(UnprintableFeatureTag));
    }
}

#[cfg(all(test, feature = "serde"))]
mod encoding_tests {
    use super::*;
    use crate::test_error::TestResult;

    const TABULAR_ON_ZERO_OFF: [u8; 11] = [2, b't', b'n', b'u', b'm', 1, b'z', b'e', b'r', b'o', 0];

    #[test]
    fn features_write_their_tags_and_values_in_order_and_read_back_from_them() -> TestResult {
        let features = FontFeatures::from([
            FontFeature::on(FeatureTag::TABULAR_FIGURES),
            FontFeature::off(FeatureTag::SLASHED_ZERO),
        ]);
        assert_eq!(postcard::to_allocvec(&features)?, TABULAR_ON_ZERO_OFF);
        assert_eq!(
            postcard::from_bytes::<FontFeatures>(&TABULAR_ON_ZERO_OFF)?,
            features
        );
        Ok(())
    }

    #[test]
    fn a_stored_tag_outside_printable_characters_is_refused() {
        let mut unprintable = TABULAR_ON_ZERO_OFF;
        unprintable[1] = 0x7F;
        assert!(postcard::from_bytes::<FontFeatures>(&unprintable).is_err());
    }
}
