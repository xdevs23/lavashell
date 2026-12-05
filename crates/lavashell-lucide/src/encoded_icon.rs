// SPDX-License-Identifier: GPL-3.0-only
use lavashell_core::prelude::Icon;
use std::convert::Infallible;

pub type Error = Infallible;

pub struct EncodedIcon(pub(crate) Icon);

impl EncodedIcon {
    #[must_use]
    pub fn icon(&'static self) -> Result<&'static Icon, Error> {
        Ok(&self.0)
    }
}
