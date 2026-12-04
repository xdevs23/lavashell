// SPDX-License-Identifier: GPL-3.0-only
use crate::{ExportableImage, Image, RecordableImage};
use std::sync::Arc;

mod sealed {
    use crate::{ExportableImage, Image};
    use std::sync::Arc;

    pub trait Sealed {}

    impl Sealed for Arc<Image> {}

    impl Sealed for ExportableImage {}
}

pub trait DiscardableImage: sealed::Sealed + RecordableImage {}

impl DiscardableImage for Arc<Image> {}

impl DiscardableImage for ExportableImage {}
