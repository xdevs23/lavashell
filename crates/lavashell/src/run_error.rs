// SPDX-License-Identifier: GPL-3.0-only
use crate::Platform;

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct RunError(pub(crate) lavashell_runtime::RunError<Platform>);
