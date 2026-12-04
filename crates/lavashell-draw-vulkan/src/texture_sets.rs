// SPDX-License-Identifier: GPL-3.0-only
use crate::blend_route::BlendRoute;
use crate::pipelines::{DESTINATION_BINDING, IMAGE_BINDING, LAYER_BINDING, MASK_BINDING};
use crate::programs::{Brushing, ProgramBrushing};
use crate::steps::Shading;
use lavashell_enum_values::enum_with_values;
use std::convert::Infallible;
use std::ops::{Index, IndexMut};

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum TextureSet {
        Layer,
        Destination,
        LayerAndDestination,
        LayerAndMask,
        LayerMaskAndDestination,
        Mask,
        MaskAndDestination,
        Image,
        ImageAndDestination,
        MaskAndImage,
        MaskImageAndDestination,
    }

    pub(crate) const ALL;
}

impl TextureSet {
    pub(crate) const fn of(shading: Shading, route: BlendRoute) -> Option<Self> {
        use ProgramBrushing::{Covered, GlyphMask, Shape};
        use Shading::{Built, External, Program};
        match (shading, route.reads_destination()) {
            (External(..) | Program(_, Covered), _) | (Built(Brushing::Shape, _), false) => None,
            (Built(Brushing::Shape, _), true) => Some(Self::Destination),
            (Built(Brushing::Layer, _) | Program(_, Shape), false) => Some(Self::Layer),
            (Built(Brushing::Layer, _) | Program(_, Shape), true) => {
                Some(Self::LayerAndDestination)
            }
            (Program(_, GlyphMask), false) => Some(Self::LayerAndMask),
            (Program(_, GlyphMask), true) => Some(Self::LayerMaskAndDestination),
            (Built(Brushing::Glyph, _), false) => Some(Self::Mask),
            (Built(Brushing::Glyph, _), true) => Some(Self::MaskAndDestination),
            (Built(Brushing::Image, _), false) => Some(Self::Image),
            (Built(Brushing::Image, _), true) => Some(Self::ImageAndDestination),
            (Built(Brushing::GlyphImage, _), false) => Some(Self::MaskAndImage),
            (Built(Brushing::GlyphImage, _), true) => Some(Self::MaskImageAndDestination),
        }
    }

    pub(crate) const fn bindings(self) -> &'static [u32] {
        match self {
            Self::Layer => &[LAYER_BINDING],
            Self::Destination => &[DESTINATION_BINDING],
            Self::LayerAndDestination => &[LAYER_BINDING, DESTINATION_BINDING],
            Self::LayerAndMask => &[LAYER_BINDING, MASK_BINDING],
            Self::LayerMaskAndDestination => &[LAYER_BINDING, MASK_BINDING, DESTINATION_BINDING],
            Self::Mask => &[MASK_BINDING],
            Self::MaskAndDestination => &[MASK_BINDING, DESTINATION_BINDING],
            Self::Image => &[IMAGE_BINDING],
            Self::ImageAndDestination => &[IMAGE_BINDING, DESTINATION_BINDING],
            Self::MaskAndImage => &[MASK_BINDING, IMAGE_BINDING],
            Self::MaskImageAndDestination => &[MASK_BINDING, IMAGE_BINDING, DESTINATION_BINDING],
        }
    }
}

#[derive(Default)]
pub(crate) struct TextureSets<T> {
    pub(crate) layer: T,
    pub(crate) destination: T,
    pub(crate) layer_and_destination: T,
    pub(crate) layer_and_mask: T,
    pub(crate) layer_mask_and_destination: T,
    pub(crate) mask: T,
    pub(crate) mask_and_destination: T,
    pub(crate) image: T,
    pub(crate) image_and_destination: T,
    pub(crate) mask_and_image: T,
    pub(crate) mask_image_and_destination: T,
}

impl<T> TextureSets<T> {
    pub(crate) fn try_build<E>(
        mut entry: impl FnMut(TextureSet) -> Result<T, E>,
    ) -> Result<Self, E> {
        Ok(Self {
            layer: entry(TextureSet::Layer)?,
            destination: entry(TextureSet::Destination)?,
            layer_and_destination: entry(TextureSet::LayerAndDestination)?,
            layer_and_mask: entry(TextureSet::LayerAndMask)?,
            layer_mask_and_destination: entry(TextureSet::LayerMaskAndDestination)?,
            mask: entry(TextureSet::Mask)?,
            mask_and_destination: entry(TextureSet::MaskAndDestination)?,
            image: entry(TextureSet::Image)?,
            image_and_destination: entry(TextureSet::ImageAndDestination)?,
            mask_and_image: entry(TextureSet::MaskAndImage)?,
            mask_image_and_destination: entry(TextureSet::MaskImageAndDestination)?,
        })
    }

    pub(crate) fn build(mut entry: impl FnMut(TextureSet) -> T) -> Self {
        let Ok(sets) = Self::try_build(|set| Ok::<_, Infallible>(entry(set)));
        sets
    }
}

impl<T> Index<TextureSet> for TextureSets<T> {
    type Output = T;

    fn index(&self, set: TextureSet) -> &T {
        match set {
            TextureSet::Layer => &self.layer,
            TextureSet::Destination => &self.destination,
            TextureSet::LayerAndDestination => &self.layer_and_destination,
            TextureSet::LayerAndMask => &self.layer_and_mask,
            TextureSet::LayerMaskAndDestination => &self.layer_mask_and_destination,
            TextureSet::Mask => &self.mask,
            TextureSet::MaskAndDestination => &self.mask_and_destination,
            TextureSet::Image => &self.image,
            TextureSet::ImageAndDestination => &self.image_and_destination,
            TextureSet::MaskAndImage => &self.mask_and_image,
            TextureSet::MaskImageAndDestination => &self.mask_image_and_destination,
        }
    }
}

impl<T> IndexMut<TextureSet> for TextureSets<T> {
    fn index_mut(&mut self, set: TextureSet) -> &mut T {
        match set {
            TextureSet::Layer => &mut self.layer,
            TextureSet::Destination => &mut self.destination,
            TextureSet::LayerAndDestination => &mut self.layer_and_destination,
            TextureSet::LayerAndMask => &mut self.layer_and_mask,
            TextureSet::LayerMaskAndDestination => &mut self.layer_mask_and_destination,
            TextureSet::Mask => &mut self.mask,
            TextureSet::MaskAndDestination => &mut self.mask_and_destination,
            TextureSet::Image => &mut self.image,
            TextureSet::ImageAndDestination => &mut self.image_and_destination,
            TextureSet::MaskAndImage => &mut self.mask_and_image,
            TextureSet::MaskImageAndDestination => &mut self.mask_image_and_destination,
        }
    }
}
