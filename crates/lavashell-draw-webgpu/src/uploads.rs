// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, WebGpuDrawError};
use crate::instance_buffer::ReservedSpace;
use lavashell_draw_gpu::{SpaceWrite, StagedBytes, StagedTexels, staged_byte_range};
use lavashell_webgpu::{
    BufferCopy, BufferWrite, CommandBuffer, CommandRecording, TexelRegion, Texture, TextureWrite,
    WebGpuDevice,
};
use std::ops::Range;

pub(crate) struct TexelUpload {
    region: TexelRegion,
    bytes: Range<usize>,
}

pub(crate) struct FrameUploads<'frame> {
    carry: Option<CommandBuffer>,
    buffers: Vec<BufferWrite<'frame>>,
    textures: Vec<TextureWrite<'frame>>,
}

impl TexelUpload {
    pub(crate) fn of(region: TexelRegion, staged: StagedTexels) -> Result<Self, WebGpuDrawError> {
        Ok(Self {
            region,
            bytes: staged.bytes()?,
        })
    }

    pub(crate) fn prepare_into<'frame>(
        &self,
        texture: &'frame Texture,
        staged: &'frame StagedBytes,
    ) -> Result<TextureWrite<'frame>, WebGpuDrawError> {
        let texels = staged_slice(staged, self.bytes.clone())?;
        (texture.prepare_write(self.region, texels))
            .map_err(WebGpuDrawError::at(BackendStep::UploadFrameData))
    }
}

fn staged_slice(staged: &StagedBytes, bytes: Range<usize>) -> Result<&[u8], WebGpuDrawError> {
    let staged_len = staged.as_bytes().len();
    (staged.as_bytes().get(bytes.clone())).ok_or(WebGpuDrawError::UnstagedBytes {
        bytes,
        staged: staged_len,
    })
}

fn carry_copy(
    device: &WebGpuDevice,
    space: &ReservedSpace,
) -> Result<Option<CommandBuffer>, WebGpuDrawError> {
    let Some(previous) = &space.carried_from else {
        return Ok(None);
    };
    let mut carry = CommandRecording::new(device);
    (carry.copy_buffer(BufferCopy {
        source: previous,
        source_offset: 0,
        destination: &space.buffer,
        destination_offset: 0,
        size: previous.size().min(space.buffer.size()),
    }))
    .map_err(WebGpuDrawError::at(BackendStep::UploadFrameData))?;
    Ok(Some(carry.finish()))
}

impl<'frame> FrameUploads<'frame> {
    pub(crate) fn of_space(
        device: &WebGpuDevice,
        space: &'frame ReservedSpace,
        writes: &[SpaceWrite],
        staged: &'frame StagedBytes,
    ) -> Result<Self, WebGpuDrawError> {
        let upload = WebGpuDrawError::at(BackendStep::UploadFrameData);
        let buffers = (writes.iter())
            .map(|write| {
                let source = staged_byte_range(write.source_offset, write.size.get())?;
                let bytes = staged_slice(staged, source)?;
                (space.buffer.prepare_write(write.destination_offset, bytes)).map_err(&upload)
            })
            .collect::<Result<_, WebGpuDrawError>>()?;
        Ok(Self {
            carry: carry_copy(device, space)?,
            buffers,
            textures: Vec::new(),
        })
    }

    pub(crate) fn add_buffer_writes(
        &mut self,
        writes: impl IntoIterator<Item = BufferWrite<'frame>>,
    ) {
        self.buffers.extend(writes);
    }

    pub(crate) fn add_texture_writes(
        &mut self,
        writes: impl IntoIterator<Item = TextureWrite<'frame>>,
    ) {
        self.textures.extend(writes);
    }

    pub(crate) fn submit_before(
        self,
        device: &WebGpuDevice,
        frame: CommandBuffer,
    ) -> Result<(), WebGpuDrawError> {
        let upload = WebGpuDrawError::at(BackendStep::UploadFrameData);
        if let Some(carry) = self.carry {
            device.submit([carry]);
        }
        for write in self.buffers {
            write.queue().map_err(&upload)?;
        }
        for write in self.textures {
            write.queue().map_err(&upload)?;
        }
        device.submit([frame]);
        Ok(())
    }
}
