// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::external_layouts::{EXTERNAL_BINDING, ExternalSet};
use crate::pipelines::{DESTINATION_BINDING, IMAGE_BINDING, LAYER_BINDING, MASK_BINDING};
use crate::steps::{DrawRun, Shading};
use crate::texture_sets::{TextureSet, TextureSets};
use lavashell_vulkan::{DescriptorPool, DescriptorSet, ImageView, SampledLayout};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextureLayout {
    Textures(TextureSet),
    External(ExternalSet),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SampledImage<View> {
    Uploaded(View),
    External(View),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextureViews<View> {
    pub(crate) layer: Option<View>,
    pub(crate) mask: Option<View>,
    pub(crate) image: Option<SampledImage<View>>,
    pub(crate) destination: Option<View>,
}

pub(crate) struct ReservedSets {
    pool: Arc<DescriptorPool>,
    unwritten: usize,
}

type WrittenViews = (TextureLayout, TextureViews<usize>);

pub(crate) struct FrameTextureSets {
    textures: TextureSets<ReservedSets>,
    external: HashMap<ExternalSet, ReservedSets>,
    written: HashMap<WrittenViews, Arc<DescriptorSet>>,
}

impl TextureLayout {
    pub(crate) const fn of(run: &DrawRun) -> Option<Self> {
        match (run.shading, TextureSet::of(run.shading, run.route)) {
            (Shading::External(brushing, sampling), _) => Some(Self::External(ExternalSet::of((
                brushing, sampling, run.route,
            )))),
            (_, Some(textures)) => Some(Self::Textures(textures)),
            (_, None) => None,
        }
    }

    pub(crate) fn samples_a_layer(self) -> bool {
        match self {
            Self::Textures(textures) => textures.bindings().contains(&LAYER_BINDING),
            Self::External(_) => false,
        }
    }
}

impl<View> SampledImage<View> {
    fn map<Mapped>(&self, mut mapped: impl FnMut(&View) -> Mapped) -> SampledImage<Mapped> {
        match self {
            Self::Uploaded(view) => SampledImage::Uploaded(mapped(view)),
            Self::External(view) => SampledImage::External(mapped(view)),
        }
    }
}

impl<View> TextureViews<View> {
    pub(crate) const fn of_layer(layer: View) -> Self {
        Self {
            layer: Some(layer),
            mask: None,
            image: None,
            destination: None,
        }
    }

    fn map<Mapped>(&self, mut mapped: impl FnMut(&View) -> Mapped) -> TextureViews<Mapped> {
        TextureViews {
            layer: self.layer.as_ref().map(&mut mapped),
            mask: self.mask.as_ref().map(&mut mapped),
            image: self.image.as_ref().map(|image| image.map(&mut mapped)),
            destination: self.destination.as_ref().map(&mut mapped),
        }
    }
}

impl ReservedSets {
    pub(crate) const fn new(pool: Arc<DescriptorPool>, sets: usize) -> Self {
        Self {
            pool,
            unwritten: sets,
        }
    }

    fn write(
        &mut self,
        views: &TextureViews<&Arc<ImageView>>,
    ) -> Result<DescriptorSet, VulkanDrawError> {
        self.unwritten =
            (self.unwritten.checked_sub(1)).ok_or(VulkanDrawError::UnreservedTextureSet)?;
        let bind = VulkanDrawError::at(BackendStep::BindFrameData);
        let mut set = (self.pool.allocate()).map_err(|failure| bind(failure.into()))?;
        let uploaded = match views.image {
            Some(SampledImage::Uploaded(view)) => Some(view),
            Some(SampledImage::External(_)) | None => None,
        };
        let sampled = [
            (LAYER_BINDING, views.layer),
            (MASK_BINDING, views.mask),
            (IMAGE_BINDING, uploaded),
            (DESTINATION_BINDING, views.destination),
        ];
        for (binding, view) in sampled
            .into_iter()
            .filter_map(|(binding, view)| Some((binding, view?)))
        {
            (set.write_sampled_image(binding, view, SampledLayout::ShaderReadOnly))
                .map_err(&bind)?;
        }
        if let Some(SampledImage::External(view)) = views.image {
            (set.write_combined_image(EXTERNAL_BINDING, view, SampledLayout::ShaderReadOnly))
                .map_err(bind)?;
        }
        Ok(set)
    }
}

impl FrameTextureSets {
    pub(crate) fn new(
        textures: TextureSets<ReservedSets>,
        external: HashMap<ExternalSet, ReservedSets>,
    ) -> Self {
        Self {
            textures,
            external,
            written: HashMap::new(),
        }
    }

    pub(crate) fn set(
        &mut self,
        layout: TextureLayout,
        views: &TextureViews<&Arc<ImageView>>,
    ) -> Result<Arc<DescriptorSet>, VulkanDrawError> {
        let missing = match self
            .written
            .entry((layout, views.map(|view| Arc::as_ptr(view).addr())))
        {
            Entry::Occupied(written) => return Ok(Arc::clone(written.get())),
            Entry::Vacant(missing) => missing,
        };
        let reserved = match layout {
            TextureLayout::Textures(textures) => &mut self.textures[textures],
            TextureLayout::External(external) => (self.external.get_mut(&external)).ok_or(
                VulkanDrawError::ExternalSamplingNotPrepared {
                    sampling: external.sampling,
                },
            )?,
        };
        Ok(Arc::clone(missing.insert(Arc::new(reserved.write(views)?))))
    }
}

#[cfg(test)]
mod tests;
