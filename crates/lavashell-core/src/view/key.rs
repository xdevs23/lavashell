// SPDX-License-Identifier: GPL-3.0-only
use lavashell_ids::UniqueId;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ViewKey(UniqueId);
