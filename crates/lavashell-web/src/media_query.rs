// SPDX-License-Identifier: GPL-3.0-only
use crate::error::WebPlatformError;
use crate::js_exception::JsException;
use web_sys::{MediaQueryList, Window};

pub(crate) fn match_media(
    window: &Window,
    query: &'static str,
) -> Result<MediaQueryList, WebPlatformError> {
    let list = window
        .match_media(query)
        .map_err(|thrown| WebPlatformError::MatchMedia {
            query: query.to_owned(),
            cause: JsException::from(thrown),
        })?;
    list.ok_or_else(|| WebPlatformError::NoMediaQueryList {
        query: query.to_owned(),
    })
}

pub(crate) fn match_media_owned(
    window: &Window,
    query: String,
) -> Result<MediaQueryList, WebPlatformError> {
    let list = window
        .match_media(&query)
        .map_err(|thrown| WebPlatformError::MatchMedia {
            query: query.clone(),
            cause: JsException::from(thrown),
        })?;
    list.ok_or(WebPlatformError::NoMediaQueryList { query })
}
