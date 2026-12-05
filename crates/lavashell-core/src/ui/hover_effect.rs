// SPDX-License-Identifier: GPL-3.0-only
use crate::effects::HoverEffect;
use crate::rebuilt::BuiltLike;
use crate::scene::DrawContext;
use crate::shape::Corners;
use std::rc::Rc;

#[derive(Clone)]
pub(crate) struct NodeHoverEffect {
    pub effect: Rc<dyn HoverEffect>,
    pub corners: Corners,
    pub context: DrawContext,
}

impl BuiltLike for NodeHoverEffect {
    fn is_built_like(&self, earlier: &Self) -> bool {
        self.effect.is_built_like(&earlier.effect)
            && self.corners == earlier.corners
            && self.context == earlier.context
    }
}
