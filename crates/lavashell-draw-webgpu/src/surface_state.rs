// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, WebGpuDrawError};
use crate::frame_constants::FrameConstants;
use crate::glyph_pages::SurfaceGlyphs;
use crate::growing_buffer::GrowingBuffer;
use crate::instance_buffer::{DeviceInstanceSpace, device_instance_space};
use crate::layouts::BindGroupLayouts;
use crate::pipelines::{BLUR_FORMAT, WORKING_FORMAT};
use crate::steps::Step;
use crate::textures::{TargetTexture, texture_size};
use lavashell_draw::{DrawError, FramesInFlight};
use lavashell_draw_gpu::{
    CountedValue, HeldImages, PathTileCache, WorkingTargetSource, WorkingTargets,
};
use lavashell_draw_shaders::ShaderResource;
use lavashell_enum_values::FlagSet;
use lavashell_webgpu::{
    BindGroup, BindGroupEntry, BindingResource, Buffer, TextureDescription, TextureSize,
    TextureUse, TextureUses, WebGpuDevice,
};
use std::sync::Arc;

pub(crate) struct SurfaceTextures {
    size: TextureSize,
    working: WorkingTargets<TargetTexture, TargetTexture>,
}

struct SurfaceTextureSource<'surface> {
    device: &'surface Arc<WebGpuDevice>,
    size: TextureSize,
}

#[derive(Default)]
pub(crate) struct FrameGroupCache {
    cached: Option<FrameGroup>,
}

struct FrameGroup {
    group: BindGroup,
    space: Arc<Buffer>,
    order: Arc<Buffer>,
    constants: Arc<Buffer>,
}

pub(crate) struct FrameBuffers<'frame> {
    pub(crate) space: &'frame Arc<Buffer>,
    pub(crate) order: &'frame Arc<Buffer>,
    pub(crate) constants: &'frame FrameConstants,
}

pub(crate) struct SurfaceState {
    pub(crate) root: TargetTexture,
    pub(crate) textures: SurfaceTextures,
    pub(crate) glyphs: SurfaceGlyphs,
    pub(crate) held: HeldImages<TargetTexture>,
    pub(crate) space: DeviceInstanceSpace,
    pub(crate) path_tiles: PathTileCache,
    pub(crate) instance_order: GrowingBuffer,
    pub(crate) frame_group: FrameGroupCache,
    frames: u64,
}

fn working_texture(
    device: &Arc<WebGpuDevice>,
    size: TextureSize,
) -> Result<TargetTexture, WebGpuDrawError> {
    TargetTexture::new(
        device,
        TextureDescription {
            format: WORKING_FORMAT,
            size,
            uses: TextureUses::new([
                TextureUse::RenderAttachment,
                TextureUse::Sampled,
                TextureUse::CopySource,
                TextureUse::CopyDestination,
            ]),
        },
    )
}

fn scratch_texture(
    device: &Arc<WebGpuDevice>,
    size: TextureSize,
) -> Result<TargetTexture, WebGpuDrawError> {
    TargetTexture::new(
        device,
        TextureDescription {
            format: BLUR_FORMAT,
            size,
            uses: TextureUses::new([TextureUse::RenderAttachment, TextureUse::Sampled]),
        },
    )
}

fn storage_entry(resource: ShaderResource, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding: resource.binding().binding,
        resource: BindingResource::Buffer {
            buffer,
            offset: 0,
            size: buffer.size(),
        },
    }
}

impl FrameGroup {
    fn binds(&self, buffers: &FrameBuffers<'_>) -> bool {
        Arc::ptr_eq(&self.space, buffers.space)
            && Arc::ptr_eq(&self.order, buffers.order)
            && (buffers.constants.buffer())
                .is_some_and(|constants| Arc::ptr_eq(&self.constants, constants))
    }
}

impl SurfaceState {
    pub(crate) fn new(
        device: &Arc<WebGpuDevice>,
        size: TextureSize,
    ) -> Result<Self, WebGpuDrawError> {
        Ok(Self {
            root: working_texture(device, size)?,
            textures: SurfaceTextures::new(size),
            glyphs: SurfaceGlyphs::new(device),
            held: HeldImages::default(),
            space: device_instance_space(),
            path_tiles: PathTileCache::default(),
            instance_order: GrowingBuffer::storage_of::<u32>(),
            frame_group: FrameGroupCache::default(),
            frames: 0,
        })
    }

    pub(crate) fn size(&self) -> TextureSize {
        self.root.texture.size()
    }

    pub(crate) fn progress(&self) -> Result<FramesInFlight, DrawError> {
        FramesInFlight::new(self.frames, self.frames)
    }

    pub(crate) const fn finish_frame(&mut self) {
        self.frames += 1;
    }
}

impl FrameGroupCache {
    pub(crate) fn bind(
        &mut self,
        device: &WebGpuDevice,
        layouts: &BindGroupLayouts,
        buffers: &FrameBuffers<'_>,
    ) -> Result<Option<&BindGroup>, WebGpuDrawError> {
        let frame_group = &mut self.cached;
        if frame_group
            .as_ref()
            .is_some_and(|known| known.binds(buffers))
        {
            return Ok(frame_group.as_ref().map(|known| &known.group));
        }
        let (Some(constants), Some(constants_buffer)) =
            (buffers.constants.binding(), buffers.constants.buffer())
        else {
            *frame_group = None;
            return Ok(None);
        };
        let entries = [
            storage_entry(ShaderResource::FrameWords, buffers.space),
            storage_entry(ShaderResource::InstanceOrder, buffers.order),
            BindGroupEntry {
                binding: ShaderResource::UniformConstants.binding().binding,
                resource: constants,
            },
        ];
        let group = BindGroup::new(device, &layouts.frame, &entries)
            .map_err(WebGpuDrawError::at(BackendStep::BindFrameData))?;
        let bound = frame_group.insert(FrameGroup {
            group,
            space: Arc::clone(buffers.space),
            order: Arc::clone(buffers.order),
            constants: Arc::clone(constants_buffer),
        });
        Ok(Some(&bound.group))
    }
}

impl WorkingTargetSource for SurfaceTextureSource<'_> {
    type Target = TargetTexture;
    type Scratch = TargetTexture;
    type Error = WebGpuDrawError;

    fn create_working(&self) -> Result<TargetTexture, WebGpuDrawError> {
        working_texture(self.device, self.size)
    }

    fn create_destination_copy(&self) -> Result<TargetTexture, WebGpuDrawError> {
        working_texture(self.device, self.size)
    }

    fn create_scratch(&self, [width, height]: [u32; 2]) -> Result<TargetTexture, WebGpuDrawError> {
        let size = texture_size(width, height)
            .ok_or(WebGpuDrawError::too_large(CountedValue::PixelCoordinate))?;
        scratch_texture(self.device, size)
    }
}

impl SurfaceTextures {
    const fn new(size: TextureSize) -> Self {
        Self {
            size,
            working: WorkingTargets::new([size.width.get(), size.height.get()]),
        }
    }

    pub(crate) fn prepare(
        &mut self,
        device: &Arc<WebGpuDevice>,
        offscreen_targets: usize,
        steps: &[Step],
    ) -> Result<(), WebGpuDrawError> {
        let source = SurfaceTextureSource {
            device,
            size: self.size,
        };
        self.working.prepare(&source, offscreen_targets, steps)
    }

    pub(crate) fn offscreen(&self) -> &[TargetTexture] {
        self.working.offscreen()
    }

    pub(crate) fn fade_views(&self) -> &[TargetTexture] {
        self.working.fade_views()
    }

    pub(crate) const fn copy(&self) -> Option<&TargetTexture> {
        self.working.copy()
    }

    pub(crate) fn scratch(&self) -> Result<&[TargetTexture; 2], WebGpuDrawError> {
        self.working
            .scratch()
            .ok_or(WebGpuDrawError::BlurWithoutScratch)
    }
}
