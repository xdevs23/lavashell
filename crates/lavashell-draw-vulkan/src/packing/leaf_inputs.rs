// SPDX-License-Identifier: GPL-3.0-only
use super::{ExternalImages, Packing, RangeId};
use crate::uploaded_images::ImageUse;
use ash::vk;
use lavashell_draw::{
    AtlasSlot, ClipStack, ExternalImageId, GlyphMaskKey, ImageHandle, ImageSource, OutlineClip,
    RoundedRectShape, ShapeId,
};
use lavashell_vulkan::ExternalSampling;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum LeafInput {
    Shape {
        id: ShapeId,
        shape: Box<RoundedRectShape>,
    },
    OutlineClips {
        clip: ClipStack,
        clips: Vec<OutlineClip>,
    },
    Mask {
        key: GlyphMaskKey,
        slot: Option<AtlasSlot>,
    },
    Image {
        source: ImageSource,
        used: ImageUse,
    },
    Bound {
        image: ExternalImageId,
        sampled: Option<(vk::Extent2D, ExternalSampling)>,
    },
}

impl Packing<'_> {
    fn read(&mut self, input: LeafInput) {
        if let RangeId::Leaf(_) = self.target {
            self.inputs.push(input);
        }
    }

    pub(super) fn shape(&mut self, id: ShapeId) -> RoundedRectShape {
        let shape = *self.shapes.shape(id);
        self.read(LeafInput::Shape {
            id,
            shape: Box::new(shape),
        });
        shape
    }

    pub(super) fn clips_of(&mut self, clip: ClipStack) -> Vec<OutlineClip> {
        let clips = self.shapes.outline_clips(clip).to_vec();
        self.read(LeafInput::OutlineClips {
            clip,
            clips: clips.clone(),
        });
        clips
    }

    pub(super) fn read_mask(&mut self, key: GlyphMaskKey) {
        let slot = self.atlas.resident(&key);
        self.read(LeafInput::Mask { key, slot });
    }

    pub(super) fn read_image(&mut self, source: &ImageSource, used: ImageUse) {
        self.read(LeafInput::Image {
            source: source.clone(),
            used,
        });
    }

    pub(super) fn read_bound(&mut self, image: &ExternalImageId) {
        let sampled = self.bound_sampling(image);
        self.read(LeafInput::Bound {
            image: image.clone(),
            sampled,
        });
    }

    fn bound_sampling(&self, image: &ExternalImageId) -> Option<(vk::Extent2D, ExternalSampling)> {
        let ExternalImages::Bound(bindings) = self.root.external else {
            return None;
        };
        let bound = bindings.get(image)?;
        Some((bound.view().image().extent(), bound.sampler().sampling()))
    }

    fn still_reads(&mut self, input: &LeafInput) -> bool {
        match input {
            LeafInput::Shape { id, shape } => self.shapes.shape(*id) == &**shape,
            LeafInput::OutlineClips { clip, clips } => {
                self.shapes.outline_clips(*clip) == clips.as_slice()
            }
            LeafInput::Mask { key, slot } => self.atlas.resident(key) == *slot,
            LeafInput::Image { source, used } => self
                .handle_of(source)
                .is_some_and(|handle| *handle == used.handle),
            LeafInput::Bound { image, sampled } => self.bound_sampling(image) == *sampled,
        }
    }

    fn handle_of<'source>(&self, source: &'source ImageSource) -> Option<&'source ImageHandle>
    where
        Self: 'source,
    {
        match (source, self.root.external) {
            (ImageSource::Decoded { image, .. }, _) => Some(image),
            (ImageSource::External { .. }, ExternalImages::Host(pixels)) => {
                pixels.handle_of(source).ok()
            }
            (ImageSource::External { .. }, ExternalImages::Bound(_)) => None,
        }
    }

    pub(super) fn reads_the_same(&mut self, inputs: &[LeafInput]) -> bool {
        (inputs.iter()).all(|input| self.still_reads(input))
    }

    pub(super) fn use_inputs(&mut self, inputs: &[LeafInput]) {
        for input in inputs {
            match input {
                LeafInput::Image { used, .. } => self.data.image_uses.push(used.clone()),
                LeafInput::Bound { image, .. } => self.data.external_uses.push(image.clone()),
                LeafInput::Shape { .. }
                | LeafInput::OutlineClips { .. }
                | LeafInput::Mask { .. } => {}
            }
        }
    }
}
