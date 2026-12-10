// SPDX-License-Identifier: GPL-3.0-only
use super::{Packing, RangeId};
use crate::frame_inputs::{ExternalSamplingKey, SampledExternal};
use crate::uploaded_images::ImageUse;
use lavashell_draw::{
    AtlasMaskKey, AtlasSlot, ClipStack, ExternalImageId, ExternalToneMap, ImageHandle, ImageSource,
    OutlineClip, RoundedRectShape, SampledTransfer, ShapeId,
};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum LeafInput<Sampling> {
    Shape {
        id: ShapeId,
        shape: Box<RoundedRectShape>,
    },
    OutlineClips {
        clip: ClipStack,
        clips: Vec<OutlineClip>,
    },
    Mask {
        key: AtlasMaskKey,
        slot: Option<AtlasSlot>,
    },
    Image {
        source: ImageSource,
        used: ImageUse,
    },
    Bound {
        image: ExternalImageId,
        transfer: SampledTransfer,
        sampled: Option<SampledExternal<Sampling>>,
        tone_map: ExternalToneMap,
    },
}

impl<Sampling: ExternalSamplingKey> Packing<'_, Sampling> {
    fn read(&mut self, input: LeafInput<Sampling>) {
        if let RangeId::Leaf(_) = self.target {
            self.inputs.push(input);
        }
    }

    pub(super) fn record_shape(&mut self, id: ShapeId) {
        let shape = *self.shapes.shape(id);
        self.read(LeafInput::Shape {
            id,
            shape: Box::new(shape),
        });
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

    pub(super) fn read_mask(&mut self, key: AtlasMaskKey) {
        if !matches!(self.target, RangeId::Leaf(_)) {
            return;
        }
        let slot = self.atlas.resident_mask(&key);
        self.read(LeafInput::Mask { key, slot });
    }

    pub(super) fn read_image(&mut self, source: &ImageSource, used: ImageUse) {
        self.read(LeafInput::Image {
            source: source.clone(),
            used,
        });
    }

    pub(super) fn read_bound(
        &mut self,
        image: &ExternalImageId,
        transfer: SampledTransfer,
        tone_map: ExternalToneMap,
    ) {
        let sampled = self.root.external.sampled(image);
        self.read(LeafInput::Bound {
            image: image.clone(),
            transfer,
            sampled,
            tone_map,
        });
    }

    fn still_reads(&mut self, input: &LeafInput<Sampling>) -> bool {
        match input {
            LeafInput::Shape { id, shape } => self.shapes.shape(*id) == &**shape,
            LeafInput::OutlineClips { clip, clips } => {
                self.shapes.outline_clips(*clip) == clips.as_slice()
            }
            LeafInput::Mask { key, slot } => self.atlas.resident_mask(key) == *slot,
            LeafInput::Image { source, used } => {
                decoded_handle(source).is_some_and(|handle| *handle == used.handle)
            }
            LeafInput::Bound {
                image,
                transfer,
                sampled,
                tone_map,
            } => {
                self.root.external.sampled(image) == *sampled
                    && ExternalToneMap::for_surface(*transfer, self.root.output_headroom)
                        == *tone_map
            }
        }
    }

    pub(super) fn reads_the_same(&mut self, inputs: &[LeafInput<Sampling>]) -> bool {
        (inputs.iter()).all(|input| self.still_reads(input))
    }

    pub(super) fn use_inputs(&mut self, inputs: &[LeafInput<Sampling>]) {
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

fn decoded_handle(source: &ImageSource) -> Option<&ImageHandle> {
    match source {
        ImageSource::Decoded { image, .. } => Some(image),
        ImageSource::External { .. } => None,
    }
}

#[cfg(test)]
mod tests;
