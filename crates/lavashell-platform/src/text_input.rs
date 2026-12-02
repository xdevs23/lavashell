// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::input_method::TextSession;
use lavashell_core::surface::SurfaceId;

#[derive(Clone, Debug, PartialEq)]
pub struct TextInputRequest {
    pub surface: SurfaceId,
    pub session: Option<TextSession>,
}
