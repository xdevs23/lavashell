// SPDX-License-Identifier: GPL-3.0-only
use super::produced_image::ProducedImage;
use super::staging::Staging;
use super::{ForeignProducerError, ProducerDevice, ProducerQueue, ProducerStep, failed_at};
use ash::vk;

pub(super) struct ProducerCommands<'d> {
    device: &'d ProducerDevice,
    pool: vk::CommandPool,
    buffer: vk::CommandBuffer,
    fence: vk::Fence,
}

const WHOLE_IMAGE: vk::ImageSubresourceRange = vk::ImageSubresourceRange {
    aspect_mask: vk::ImageAspectFlags::COLOR,
    base_mip_level: 0,
    level_count: 1,
    base_array_layer: 0,
    layer_count: 1,
};

impl<'d> ProducerCommands<'d> {
    pub(super) fn new(device: &'d ProducerDevice) -> Result<Self, ForeignProducerError> {
        let raw = device.raw();
        let info = vk::CommandPoolCreateInfo::default().queue_family_index(device.family());
        // SAFETY: ash 0.38 offers vkCreateCommandPool only as an unsafe function. The queue family is the one the
        // producer device was created with, and the device is live.
        let pool = unsafe { raw.create_command_pool(&info, None) }
            .map_err(failed_at(ProducerStep::CreateCommandPool))?;
        let mut commands = Self {
            device,
            pool,
            buffer: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
        };
        let allocation = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: ash 0.38 offers vkAllocateCommandBuffers only as an unsafe function. The pool was created on this
        // device just above, and the info asks for one primary buffer.
        let buffers = unsafe { raw.allocate_command_buffers(&allocation) }
            .map_err(failed_at(ProducerStep::AllocateCommandBuffer))?;
        commands.buffer =
            (buffers.first().copied()).ok_or(ForeignProducerError::NoCommandBuffer)?;
        // SAFETY: ash 0.38 offers vkCreateFence only as an unsafe function. The create info describes an unsignaled
        // fence, and the device is live.
        commands.fence = unsafe { raw.create_fence(&vk::FenceCreateInfo::default(), None) }
            .map_err(failed_at(ProducerStep::CreateFence))?;
        Ok(commands)
    }

    pub(super) fn record_upload(
        &self,
        staging: &Staging<'_>,
        image: &ProducedImage<'_>,
        copies: &[vk::BufferImageCopy],
    ) -> Result<(), ForeignProducerError> {
        let raw = self.device.raw();
        let begin = vk::CommandBufferBeginInfo::default()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: ash 0.38 offers vkBeginCommandBuffer only as an unsafe function. The buffer was allocated from the
        // pool of this device and was never recorded.
        unsafe { raw.begin_command_buffer(self.buffer, &begin) }
            .map_err(failed_at(ProducerStep::BeginCommands))?;
        let to_transfer = barrier(image.image())
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        // SAFETY: ash 0.38 offers vkCmdPipelineBarrier only as an unsafe function. The buffer is recording, and the
        // barrier moves the whole image, which nothing used before, to the layout of the copy below.
        unsafe {
            raw.cmd_pipeline_barrier(
                self.buffer,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_transfer],
            );
        }
        // SAFETY: ash 0.38 offers vkCmdCopyBufferToImage only as an unsafe function. The buffer is recording. The
        // staging buffer and the image belong to this device, have the transfer source and destination usages, and
        // the image is in the transfer destination layout. Each region copies one whole plane of the format of the
        // image from the bytes `require_plane_bytes` checked against that plane, which the staging buffer holds one
        // plane after the other at the offsets of `plane_copies`, so every region lies inside the buffer and the
        // image.
        unsafe {
            raw.cmd_copy_buffer_to_image(
                self.buffer,
                staging.buffer(),
                image.image(),
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                copies,
            );
        }
        let to_foreign = barrier(image.image())
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::GENERAL)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .src_queue_family_index(self.device.family())
            .dst_queue_family_index(vk::QUEUE_FAMILY_FOREIGN_EXT);
        // SAFETY: ash 0.38 offers vkCmdPipelineBarrier only as an unsafe function. The buffer is recording, and the
        // producer device enabled `VK_EXT_queue_family_foreign`. The barrier makes the copy available and releases
        // the image from the queue family of this buffer to the foreign queue family, in the general layout an
        // importer acquires it in.
        unsafe {
            raw.cmd_pipeline_barrier(
                self.buffer,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[to_foreign],
            );
        }
        // SAFETY: ash 0.38 offers vkEndCommandBuffer only as an unsafe function. The buffer is recording.
        unsafe { raw.end_command_buffer(self.buffer) }.map_err(failed_at(ProducerStep::EndCommands))
    }

    pub(super) fn submit_and_wait(
        &self,
        queue: &mut ProducerQueue,
    ) -> Result<(), ForeignProducerError> {
        let raw = self.device.raw();
        let buffers = [self.buffer];
        let submit = vk::SubmitInfo::default().command_buffers(&buffers);
        // SAFETY: ash 0.38 offers vkQueueSubmit only as an unsafe function. The queue and the fence belong to this
        // device, the fence is unsignaled, and the buffer ended its recording. Vulkan requires the queue to be
        // externally synchronized: the queue handle lives only in the `ProducerQueue` that `ForeignProducer` owns
        // beside this device, which is neither `Copy` nor `Clone`, and this call borrows it mutably through the
        // submission, which `ForeignProducer::produce` can lend only while it holds the producer mutably. No other
        // call on any thread submits to the queue meanwhile.
        unsafe { raw.queue_submit(queue.raw, &[submit], self.fence) }
            .map_err(failed_at(ProducerStep::Submit))?;
        // SAFETY: ash 0.38 offers vkWaitForFences only as an unsafe function. The fence belongs to this device and was
        // submitted just above, so it signals once the submission completes.
        unsafe { raw.wait_for_fences(&[self.fence], true, u64::MAX) }
            .map_err(failed_at(ProducerStep::WaitForFence))
    }
}

fn barrier(image: vk::Image) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(WHOLE_IMAGE)
}

impl Drop for ProducerCommands<'_> {
    fn drop(&mut self) {
        let raw = self.device.raw();
        // SAFETY: ash 0.38 offers vkDestroyFence only as an unsafe function. The fence belongs to this device or is
        // null, and its submission completed, was never made, or the device was lost while waiting for it.
        unsafe { raw.destroy_fence(self.fence, None) };
        // SAFETY: ash 0.38 offers vkDestroyCommandPool only as an unsafe function. The pool belongs to this device,
        // and its only buffer completed its submission, was never submitted, or the device was lost while waiting
        // for it.
        unsafe { raw.destroy_command_pool(self.pool, None) };
    }
}
