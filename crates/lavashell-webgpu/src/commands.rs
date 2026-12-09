// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    BindGroup, DynamicOffset, JsException, RenderPipeline, TexelOrigin, TexelRegion, Texture,
    TextureSize, TextureUse, TextureView, WebGpuDevice, WebGpuError,
};
use js_sys::JsNullable;
use send_wrapper::SendWrapper;
use std::marker::PhantomData;
use web_sys::{
    GpuColorDict, GpuCommandBuffer, GpuCommandEncoder, GpuLoadOp, GpuRenderPassColorAttachment,
    GpuRenderPassDescriptor, GpuRenderPassEncoder, GpuStoreOp,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColorLoad {
    Clear(ClearColor),
    Keep,
}

#[derive(Clone, Copy)]
pub struct TexelCopy<'a> {
    pub source: &'a Texture,
    pub source_origin: TexelOrigin,
    pub destination: &'a Texture,
    pub destination_origin: TexelOrigin,
    pub size: TextureSize,
}

pub struct CommandRecording {
    raw: SendWrapper<GpuCommandEncoder>,
}

pub struct RenderPass<'a> {
    raw: SendWrapper<GpuRenderPassEncoder>,
    recording: PhantomData<&'a mut CommandRecording>,
}

pub struct CommandBuffer {
    raw: SendWrapper<GpuCommandBuffer>,
}

impl CommandRecording {
    #[must_use]
    pub fn new(device: &WebGpuDevice) -> Self {
        Self {
            raw: SendWrapper::new(device.raw().create_command_encoder()),
        }
    }

    pub fn render_pass(
        &mut self,
        target: &TextureView,
        load: ColorLoad,
    ) -> Result<RenderPass<'_>, WebGpuError> {
        let load_op = match load {
            ColorLoad::Clear(_) => GpuLoadOp::Clear,
            ColorLoad::Keep => GpuLoadOp::Load,
        };
        let attachment = GpuRenderPassColorAttachment::new_with_gpu_texture_view(
            load_op,
            GpuStoreOp::Store,
            target.raw(),
        );
        if let ColorLoad::Clear(color) = load {
            attachment.set_clear_value_gpu_color_dict(&GpuColorDict::new(
                color.alpha,
                color.blue,
                color.green,
                color.red,
            ));
        }
        let descriptor = GpuRenderPassDescriptor::new(&[JsNullable::wrap(attachment)]);
        let raw = (self.raw.begin_render_pass(&descriptor))
            .map_err(|thrown| WebGpuError::BeginRenderPass(JsException::from(thrown)))?;
        Ok(RenderPass {
            raw: SendWrapper::new(raw),
            recording: PhantomData,
        })
    }

    pub fn copy_texture(&mut self, copy: TexelCopy<'_>) -> Result<(), WebGpuError> {
        let TexelCopy {
            source,
            source_origin,
            destination,
            destination_origin,
            size,
        } = copy;
        source.require(TextureUse::CopySource)?;
        destination.require(TextureUse::CopyDestination)?;
        if source.format() != destination.format() {
            return Err(WebGpuError::CopyFormats {
                source_format: source.format(),
                destination_format: destination.format(),
            });
        }
        source.require_inside(TexelRegion {
            origin: source_origin,
            size,
        })?;
        destination.require_inside(TexelRegion {
            origin: destination_origin,
            size,
        })?;
        (self.raw)
            .copy_texture_to_texture_with_gpu_extent_3d_dict(
                &source.copy_at(source_origin),
                &destination.copy_at(destination_origin),
                &size.extent(),
            )
            .map_err(|thrown| WebGpuError::CopyTexture(JsException::from(thrown)))
    }

    #[must_use]
    pub fn finish(self) -> CommandBuffer {
        CommandBuffer {
            raw: SendWrapper::new(self.raw.finish()),
        }
    }
}

impl RenderPass<'_> {
    pub fn set_pipeline(&mut self, pipeline: &RenderPipeline) {
        self.raw.set_pipeline(pipeline.raw());
    }

    pub fn set_bind_group<const OFFSETS: usize>(
        &mut self,
        index: u32,
        group: &BindGroup,
        dynamic_offsets: [DynamicOffset; OFFSETS],
    ) -> Result<(), WebGpuError> {
        let offsets = dynamic_offsets.map(DynamicOffset::get);
        let count = u32::try_from(offsets.len()).map_err(WebGpuError::DynamicOffsetCount)?;
        self.raw
            .set_bind_group_with_u32_slice_and_u32_and_dynamic_offsets_data_length(
                index,
                Some(group.raw()),
                &offsets,
                0,
                count,
            )
            .map_err(|thrown| WebGpuError::SetBindGroup(JsException::from(thrown)))
    }

    pub fn set_scissor(&mut self, region: TexelRegion) {
        self.raw.set_scissor_rect(
            region.origin.x,
            region.origin.y,
            region.size.width.get(),
            region.size.height.get(),
        );
    }

    pub fn draw(&mut self, vertex_count: u32, instance_count: u32, first_instance: u32) {
        self.raw
            .draw_with_instance_count_and_first_vertex_and_first_instance(
                vertex_count,
                instance_count,
                0,
                first_instance,
            );
    }
}

impl Drop for RenderPass<'_> {
    fn drop(&mut self) {
        self.raw.end();
    }
}

impl CommandBuffer {
    pub(crate) fn into_raw(self) -> GpuCommandBuffer {
        self.raw.take()
    }
}
