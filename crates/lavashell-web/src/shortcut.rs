// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use lavashell_web_host::ShortcutModifier;
use web_sys::Navigator;

pub(crate) fn shortcut_modifier(
    navigator: &Navigator,
) -> Result<ShortcutModifier, WebPlatformError> {
    let client_hints = navigator.user_agent_data();
    let platform = if client_hints.is_undefined() {
        navigator
            .platform()
            .map_err(|thrown| WebPlatformError::ReadPlatform(JsException::from(thrown)))?
    } else {
        client_hints.platform()
    };
    Ok(ShortcutModifier::for_platform(&platform))
}
