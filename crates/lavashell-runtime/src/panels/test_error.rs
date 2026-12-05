// SPDX-License-Identifier: GPL-3.0-only
use lavashell_ids::IdsExhausted;

#[derive(Debug, thiserror::Error)]
pub(crate) enum PanelsTestError {
    #[error("the surface has no panel")]
    NoPanel,
    #[error("the surface ids ran out")]
    SurfaceIds(#[from] IdsExhausted),
}
