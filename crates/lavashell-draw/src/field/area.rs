// SPDX-License-Identifier: GPL-3.0-only
use super::narrowed;
use crate::DrawError;
use crate::scalar::FiniteScalar;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FieldArea {
    Below(FiniteScalar),
    Between(FieldBand),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldBand {
    inner: FiniteScalar,
    outer: FiniteScalar,
}

impl FieldBand {
    pub fn new(inner: FiniteScalar, outer: FiniteScalar) -> Result<Self, DrawError> {
        if inner < outer {
            Ok(Self { inner, outer })
        } else {
            Err(DrawError::EmptyFieldBand {
                inner: inner.get(),
                outer: outer.get(),
            })
        }
    }

    #[must_use]
    pub const fn inner(self) -> FiniteScalar {
        self.inner
    }

    #[must_use]
    pub const fn outer(self) -> FiniteScalar {
        self.outer
    }
}

impl FieldArea {
    pub const INSIDE: Self = Self::Below(FiniteScalar::ZERO);

    #[must_use]
    pub const fn outermost_level(self) -> f64 {
        match self {
            Self::Below(level) => level.get(),
            Self::Between(band) => band.outer.get(),
        }
    }

    pub(crate) fn narrowed(self) -> Result<Self, DrawError> {
        Ok(match self {
            Self::Below(level) => {
                let [level] = narrowed([level.get()])?;
                Self::Below(FiniteScalar::new(level)?)
            }
            Self::Between(band) => {
                let [inner, outer] = narrowed([band.inner.get(), band.outer.get()])?;
                Self::Between(FieldBand::new(
                    FiniteScalar::new(inner)?,
                    FiniteScalar::new(outer)?,
                )?)
            }
        })
    }
}
