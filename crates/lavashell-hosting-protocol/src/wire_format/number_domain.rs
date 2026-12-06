// SPDX-License-Identifier: GPL-3.0-only

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberDomain {
    Finite,
    CornerRadius,
}

impl NumberDomain {
    pub(super) fn admits(self, number: f64) -> bool {
        match self {
            Self::Finite => number.is_finite(),
            Self::CornerRadius => number >= 0.0,
        }
    }

    pub(super) fn inside_struct(self, name: &str) -> Self {
        match name {
            "Corners" => Self::CornerRadius,
            _ => self,
        }
    }
}
