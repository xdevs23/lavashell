// SPDX-License-Identifier: GPL-3.0-only

use crate::units::{Dp, Sp};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Scaling {
    Linear(f64),
    Table(
        #[cfg_attr(feature = "serde", serde(with = "crate::encoding::shared_slice"))]
        Arc<[(Sp, Dp)]>,
    ),
}
