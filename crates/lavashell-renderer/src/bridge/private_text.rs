// SPDX-License-Identifier: GPL-3.0-only
use super::text::record_run;
use super::{BridgeError, Recording};
use lavashell_core::prelude::{Dp, Rect, TextStyle};
use lavashell_core::protected_text::PrivateText;
use lavashell_draw::LeafDraft;

pub(super) fn record(
    recording: &Recording<'_>,
    text: &PrivateText,
    rect: Rect,
    style: &TextStyle<Dp>,
    leaf: &mut LeafDraft,
) -> Result<(), BridgeError> {
    record_run(recording, rect, style, leaf, |request| {
        recording.text().private_run(text, style, request)
    })
}
