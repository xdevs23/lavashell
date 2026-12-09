// SPDX-License-Identifier: GPL-3.0-only
use lavashell_webgpu::TextureView;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy)]
pub(crate) struct ViewIdentity<'frame>(pub(crate) &'frame TextureView);

impl PartialEq for ViewIdentity<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for ViewIdentity<'_> {}

impl Hash for ViewIdentity<'_> {
    fn hash<State: Hasher>(&self, state: &mut State) {
        std::ptr::hash(self.0, state);
    }
}
