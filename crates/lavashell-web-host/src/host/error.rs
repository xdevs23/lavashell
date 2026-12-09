// SPDX-License-Identifier: GPL-3.0-only
use crate::display::UnusableLayout;
use lavashell_ids::IdsExhausted;
use lavashell_platform::PlatformRequest;

#[derive(Debug, thiserror::Error)]
pub enum WebHostError {
    #[error("the canvas layout cannot be shown")]
    Layout(#[from] UnusableLayout),
    #[error("the host ran out of input serials")]
    NumberInputSerial(#[source] IdsExhausted),
    #[error("a web host does not support the request {0:?}")]
    Unsupported(Box<PlatformRequest>),
}
