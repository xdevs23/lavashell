// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, VulkanDrawError};
use crate::pipelines::{LAYER_BINDING, PipelineKey, Pipelines, render_pass};
use crate::recorder::written_area;
use crate::records::{DecodeConstants, EncodeConstants, floats};
use crate::sampled_state::SAMPLED;
use crate::shader_codes::{OutputChannels, ShaderCode};
use crate::steps::PassClear;
use crate::surface_state::{ResidentTarget, TargetImage, created};
use crate::texture_sets::TextureSet;
use ash::vk;
use lavashell_draw::{
    ColorPrimaries, DrawError, GamutMatrix, OutputColorSpace, OutputEncoding, PixelBuffer,
    PixelExtent, PixelRange, PixelStorage, Rgb10A2Pixel,
};
use lavashell_enum_values::enum_with_values;
use lavashell_vulkan::{
    AttachmentLoad, ColorFormat, DescriptorPool, DescriptorSet, Device, ImageFormat, Recording,
    RenderPass, RenderTarget, RenderTargetFramebuffer, SampledLayout, ShaderStage,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::num::NonZeroU32;
use std::sync::Arc;

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum OutputTexels {
        Rgba8,
        Bgra8,
        Rgba8Srgb,
        Bgra8Srgb,
        Rgb10A2,
        Bgr10A2,
        Rgba16F,
    }

    pub(crate) const ALL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TargetPixels {
    Kept,
    Replaced,
}

impl TargetPixels {
    const fn of(target: &RenderTarget) -> Self {
        if target.keeps_its_pixels() {
            Self::Kept
        } else {
            Self::Replaced
        }
    }

    const fn load(self) -> AttachmentLoad {
        match self {
            Self::Kept => AttachmentLoad::Load,
            Self::Replaced => AttachmentLoad::DontCare,
        }
    }
}

struct OutputTarget {
    texels: OutputTexels,
    color_space: vk::ColorSpaceKHR,
    space: OutputColorSpace,
}

const fn output(
    texels: OutputTexels,
    color_space: vk::ColorSpaceKHR,
    space: OutputColorSpace,
) -> OutputTarget {
    OutputTarget {
        texels,
        color_space,
        space,
    }
}

const OUTPUT_TARGETS: [OutputTarget; 10] = [
    output(
        OutputTexels::Rgba8,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8,
    ),
    output(
        OutputTexels::Bgra8,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8,
    ),
    output(
        OutputTexels::Rgba8Srgb,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
    ),
    output(
        OutputTexels::Bgra8Srgb,
        vk::ColorSpaceKHR::SRGB_NONLINEAR,
        OutputColorSpace::SrgbRgba8EncodedOnWrite,
    ),
    output(
        OutputTexels::Rgba8,
        vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        OutputColorSpace::DisplayP3Rgba8,
    ),
    output(
        OutputTexels::Bgra8,
        vk::ColorSpaceKHR::DISPLAY_P3_NONLINEAR_EXT,
        OutputColorSpace::DisplayP3Rgba8,
    ),
    output(
        OutputTexels::Rgb10A2,
        vk::ColorSpaceKHR::HDR10_ST2084_EXT,
        OutputColorSpace::Rec2020PqRgb10A2,
    ),
    output(
        OutputTexels::Bgr10A2,
        vk::ColorSpaceKHR::HDR10_ST2084_EXT,
        OutputColorSpace::Rec2020PqRgb10A2,
    ),
    output(
        OutputTexels::Rgba16F,
        vk::ColorSpaceKHR::EXTENDED_SRGB_LINEAR_EXT,
        OutputColorSpace::ScRgbRgba16F,
    ),
    output(
        OutputTexels::Rgba16F,
        vk::ColorSpaceKHR::BT2020_LINEAR_EXT,
        OutputColorSpace::WorkingRgba16F,
    ),
];

fn output_target(
    format: ImageFormat,
    color_space: vk::ColorSpaceKHR,
) -> Option<&'static OutputTarget> {
    (OUTPUT_TARGETS.iter()).find(|output| {
        ImageFormat::Known(output.texels.format().format()) == format
            && output.color_space == color_space
    })
}

pub(crate) fn surface_encoding(format: vk::SurfaceFormatKHR) -> Option<OutputColorSpace> {
    output_target(ImageFormat::Known(format.format), format.color_space).map(|output| output.space)
}

fn swap_red_and_blue_fields(packed: u32) -> u32 {
    (packed & 0xC00F_FC00) | (packed & 0x3FF) << 20 | (packed >> 20) & 0x3FF
}

fn packed_pixels(bytes: &[u8], unpack: impl Fn(u32) -> u32) -> PixelStorage {
    let (texels, _partial_texel) = bytes.as_chunks::<4>();
    PixelStorage::Rgb10A2(
        (texels.iter())
            .map(|texel| Rgb10A2Pixel::from_packed(unpack(u32::from_le_bytes(*texel))))
            .collect(),
    )
}

impl OutputTexels {
    pub(crate) const fn format(self) -> ColorFormat {
        match self {
            Self::Rgba8 => ColorFormat::R8G8B8A8Unorm,
            Self::Bgra8 => ColorFormat::B8G8R8A8Unorm,
            Self::Rgba8Srgb => ColorFormat::R8G8B8A8Srgb,
            Self::Bgra8Srgb => ColorFormat::B8G8R8A8Srgb,
            Self::Rgb10A2 => ColorFormat::A2B10G10R10UnormPack32,
            Self::Bgr10A2 => ColorFormat::A2R10G10B10UnormPack32,
            Self::Rgba16F => ColorFormat::R16G16B16A16Sfloat,
        }
    }

    fn storage(self, bytes: &[u8]) -> PixelStorage {
        let (bytes_of_eight_bit, _partial_texel) = bytes.as_chunks::<4>();
        match self {
            Self::Rgba8 | Self::Rgba8Srgb => PixelStorage::Rgba8(bytes_of_eight_bit.to_vec()),
            Self::Bgra8 | Self::Bgra8Srgb => PixelStorage::Rgba8(
                (bytes_of_eight_bit.iter())
                    .map(|&[blue, green, red, alpha]| [red, green, blue, alpha])
                    .collect(),
            ),
            Self::Rgb10A2 => packed_pixels(bytes, |packed| packed),
            Self::Bgr10A2 => packed_pixels(bytes, swap_red_and_blue_fields),
            Self::Rgba16F => {
                let (texels, _partial_texel) = bytes.as_chunks::<8>();
                PixelStorage::Rgba16F(texels.iter().map(|texel| bytemuck::cast(*texel)).collect())
            }
        }
    }
}

pub(crate) struct OutputImage {
    texels: OutputTexels,
    space: OutputColorSpace,
    pixels: TargetPixels,
}

impl OutputImage {
    pub(crate) fn of(target: &RenderTarget, device: &Device) -> Result<Self, VulkanDrawError> {
        let (format, color_space) = (target.format(), target.color_space());
        let found = (output_target(format, color_space))
            .filter(|found| device.physical_device().renders_into(found.texels.format()))
            .ok_or(VulkanDrawError::RenderTargetFormat {
                format,
                color_space,
            })?;
        Ok(Self {
            texels: found.texels,
            space: found.space,
            pixels: TargetPixels::of(target),
        })
    }

    pub(crate) const fn format(&self) -> ColorFormat {
        self.texels.format()
    }

    pub(crate) const fn target_pixels(&self) -> TargetPixels {
        self.pixels
    }

    pub(crate) const fn encoding(&self) -> PipelineKey {
        PipelineKey::Encode(self.texels)
    }

    fn constants(&self) -> Result<EncodeConstants, DrawError> {
        let (channels, code_steps) = match self.space.encoder_code_steps() {
            Some([color, .., alpha]) => {
                (OutputChannels::Codes, [f32::from(color), f32::from(alpha)])
            }
            None => (OutputChannels::Floats, [0.0; 2]),
        };
        Ok(EncodeConstants {
            working_to_output: matrix_rows(OutputEncoding::new(self.space).working_to_output())?,
            code_steps,
            transfer: self.space.encoder_transfer().code(),
            channels: channels.code(),
        })
    }

    fn decode_constants(&self, clear: &PassClear) -> Result<DecodeConstants, DrawError> {
        let output_to_working = self.space.primaries().to_primaries(ColorPrimaries::Rec2020);
        Ok(DecodeConstants {
            clear: clear.color,
            output_to_working: matrix_rows(output_to_working)?,
            transfer: self.space.encoder_transfer().code(),
            alignment_padding: [0; 3],
        })
    }

    pub(crate) fn pixels(
        &self,
        extent: PixelExtent,
        bytes: &[u8],
    ) -> Result<PixelBuffer, DrawError> {
        PixelBuffer::new(extent, self.texels.storage(bytes))
    }
}

fn matrix_rows(matrix: GamutMatrix) -> Result<[[f32; 4]; 3], DrawError> {
    let [red, green, blue] = matrix.rows();
    let row = |[a, b, c]: [f64; 3]| floats([a, b, c, 0.0]);
    Ok([row(red)?, row(green)?, row(blue)?])
}

pub(crate) struct SurfaceOutput {
    working: Arc<DescriptorSet>,
    passes: EncodePasses,
    targets: Vec<EncodedTarget>,
}

#[derive(Default)]
struct EncodePasses(HashMap<(OutputTexels, TargetPixels), Arc<RenderPass>>);

impl EncodePasses {
    fn pass(
        &mut self,
        device: &Arc<Device>,
        output: &OutputImage,
    ) -> Result<Arc<RenderPass>, VulkanDrawError> {
        match self.0.entry((output.texels, output.pixels)) {
            Entry::Occupied(known) => Ok(Arc::clone(known.get())),
            Entry::Vacant(missing) => {
                let pass = render_pass(device, output.format(), output.pixels.load())?;
                Ok(Arc::clone(missing.insert(pass)))
            }
        }
    }
}

struct EncodedTarget {
    framebuffer: RenderTargetFramebuffer,
    pixels: Option<Arc<DescriptorSet>>,
}

impl SurfaceOutput {
    pub(crate) fn new(
        pipelines: &Pipelines,
        root: &ResidentTarget,
    ) -> Result<Self, VulkanDrawError> {
        let layout = &pipelines.shapes().sets.textures[TextureSet::Layer];
        let mut working =
            created(DescriptorPool::new(layout, NonZeroU32::MIN).and_then(|pool| pool.allocate()))?;
        let view = root.target().view();
        created(working.write_sampled_image(LAYER_BINDING, view, SampledLayout::ShaderReadOnly))?;
        Ok(Self {
            working: Arc::new(working),
            passes: EncodePasses::default(),
            targets: Vec::new(),
        })
    }

    pub(crate) fn record(
        &mut self,
        recording: &mut Recording,
        pipelines: &Pipelines,
        target: &RenderTarget,
        output: &OutputImage,
        region: &PixelRange,
    ) -> Result<(), DrawError> {
        let constants = output.constants()?;
        let Some(area) = written_area(region)? else {
            return Ok(());
        };
        let working = Arc::clone(&self.working);
        let pipeline = pipelines.pipeline(output.encoding())?;
        let framebuffer = &self
            .target_of(pipelines.device(), target, output)?
            .framebuffer;
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        let tiles = framebuffer.aligned_area(area).map_err(&record)?;
        (recording.record_render_target_pass_over(framebuffer, tiles, |pass| {
            pass.set_scissor(area)?;
            pass.bind_pipeline(pipeline)?;
            pass.bind_descriptor_sets(&[&working])?;
            pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
            pass.draw(3, 1, 0)
        }))
        .map_err(record)?;
        Ok(())
    }

    pub(crate) fn decode(
        &mut self,
        recording: &mut Recording,
        pipelines: &Pipelines,
        into: &TargetImage,
        target: &RenderTarget,
        output: &OutputImage,
        clear: &PassClear,
    ) -> Result<(), DrawError> {
        let constants = output.decode_constants(clear)?;
        let Some(area) = written_area(&clear.range)? else {
            return Ok(());
        };
        let pipeline = pipelines.pipeline(PipelineKey::Decode)?;
        let encoded = self.target_of(pipelines.device(), target, output)?;
        let pixels = match &encoded.pixels {
            Some(pixels) => Arc::clone(pixels),
            None => Arc::clone(encoded.pixels.insert(sampled_target(pipelines, target)?)),
        };
        let record = VulkanDrawError::at(BackendStep::RecordFrame);
        (recording.transition(target, SAMPLED)).map_err(&record)?;
        let loading = into.loading();
        let tiles = loading.aligned_area(area).map_err(&record)?;
        (recording.record_render_pass_over(loading, tiles, |pass| {
            pass.set_scissor(area)?;
            pass.bind_pipeline(pipeline)?;
            pass.bind_descriptor_sets(&[&pixels])?;
            pass.push_constants(ShaderStage::Fragment, bytemuck::bytes_of(&constants))?;
            pass.draw(3, 1, 0)
        }))
        .map_err(record)?;
        Ok(())
    }

    fn target_of(
        &mut self,
        device: &Arc<Device>,
        target: &RenderTarget,
        output: &OutputImage,
    ) -> Result<&mut EncodedTarget, VulkanDrawError> {
        let pass = self.passes.pass(device, output)?;
        let known = (self.targets.iter()).position(|known| {
            known.framebuffer.draws_into(target)
                && Arc::ptr_eq(known.framebuffer.render_pass(), &pass)
        });
        let index = if let Some(index) = known {
            index
        } else {
            self.targets.push(EncodedTarget {
                framebuffer: created(RenderTargetFramebuffer::new(&pass, target))?,
                pixels: None,
            });
            self.targets.len() - 1
        };
        Ok(&mut self.targets[index])
    }
}

fn sampled_target(
    pipelines: &Pipelines,
    target: &RenderTarget,
) -> Result<Arc<DescriptorSet>, VulkanDrawError> {
    let layout = &pipelines.shapes().sets.textures[TextureSet::Layer];
    let mut set =
        created(DescriptorPool::new(layout, NonZeroU32::MIN).and_then(|pool| pool.allocate()))?;
    created(set.write_render_target(LAYER_BINDING, target, SampledLayout::ShaderReadOnly))?;
    Ok(Arc::new(set))
}

#[cfg(test)]
mod tests;
