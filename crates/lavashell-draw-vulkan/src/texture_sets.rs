// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::programs::Brushing;
use lavashell_enum_values::enum_with_values;
use std::ops::{Index, IndexMut};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum TextureSet {
        Layer,
        Destination,
        LayerAndDestination,
    }

    pub(crate) const ALL;
}

impl TextureSet {
    pub(crate) const fn of(brushing: Brushing, route: BlendRoute) -> Option<Self> {
        match (brushing, route.reads_destination()) {
            (Brushing::Shape, false) => None,
            (Brushing::Shape, true) => Some(Self::Destination),
            (Brushing::Layer, false) => Some(Self::Layer),
            (Brushing::Layer, true) => Some(Self::LayerAndDestination),
        }
    }
}

#[derive(Default)]
pub(crate) struct TextureSets<T> {
    pub(crate) layer: T,
    pub(crate) destination: T,
    pub(crate) layer_and_destination: T,
}

impl<T> Index<TextureSet> for TextureSets<T> {
    type Output = T;

    fn index(&self, set: TextureSet) -> &T {
        match set {
            TextureSet::Layer => &self.layer,
            TextureSet::Destination => &self.destination,
            TextureSet::LayerAndDestination => &self.layer_and_destination,
        }
    }
}

impl<T> IndexMut<TextureSet> for TextureSets<T> {
    fn index_mut(&mut self, set: TextureSet) -> &mut T {
        match set {
            TextureSet::Layer => &mut self.layer,
            TextureSet::Destination => &mut self.destination,
            TextureSet::LayerAndDestination => &mut self.layer_and_destination,
        }
    }
}
