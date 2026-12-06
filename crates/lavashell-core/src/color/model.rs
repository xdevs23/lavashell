// SPDX-License-Identifier: GPL-3.0-only

use super::Gamut;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Model {
    Oklch,
    Oklab,
    Encoded(Gamut),
    Linear(Gamut),
}
