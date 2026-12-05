// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::protected_text::PrivateText;

#[derive(Debug, thiserror::Error)]
#[error("the private text does not pass through its wire encoding")]
pub struct PrivateTextEncodingError(#[from] postcard::Error);

pub fn private_text(value: &str, mask: char) -> Result<PrivateText, PrivateTextEncodingError> {
    Ok(postcard::from_bytes(&postcard::to_allocvec(&(
        value.as_bytes(),
        mask,
    ))?)?)
}

#[cfg(test)]
mod tests;
