// SPDX-License-Identifier: GPL-3.0-only
use super::Recording;
use super::transition::{Tracked, Unordered};
use crate::{Error, Image};
use std::sync::Arc;

pub(crate) fn leave_write_unordered(
    recording: &mut Recording,
    image: &Arc<Image>,
) -> Result<(), Error> {
    let tracked = recording.images.state(image)?;
    let written = Tracked {
        state: tracked.state,
        unordered: Unordered::Write,
    };
    recording.images.set(image, written);
    Ok(())
}
