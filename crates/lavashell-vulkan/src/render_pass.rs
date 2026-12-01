// SPDX-License-Identifier: GPL-3.0-only
use crate::error::next_step_after;
use crate::{
    ColorFormat, Device, Error, ImageState, ImageView, RenderTarget, SampledLayout, ShaderStage,
    ShaderStages,
};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::num::{NonZeroU32, TryFromIntError};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentLoad {
    Clear,
    Load,
    DontCare,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttachmentLayout {
    ColorAttachment,
    ShaderReadOnly,
    TransferSource,
    General,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorAttachment {
    pub format: ColorFormat,
    pub load: AttachmentLoad,
    pub final_layout: AttachmentLayout,
}

#[derive(Debug, thiserror::Error)]
pub enum PassError {
    #[error("the device cannot render into {0:?}")]
    AttachmentFormat(ColorFormat),
    #[error("cannot create a render pass")]
    Create(#[source] vk::Result),
    #[error("the render pass draws into {pass:?}, but the view has {view:?}")]
    ViewFormat { pass: ColorFormat, view: vk::Format },
    #[error("the framebuffer is wider or taller than 65535 pixels")]
    FramebufferExtent(#[source] TryFromIntError),
    #[error("cannot create a framebuffer")]
    CreateFramebuffer(#[source] vk::Result),
    #[error("the render area {0:?} is empty or reaches outside the framebuffer")]
    RenderArea(vk::Rect2D),
    #[error("the scissor {0:?} reaches outside the render area")]
    Scissor(vk::Rect2D),
    #[error(
        "the render pass starts its attachment with {load:?}, which does not match the clear color {color:?}"
    )]
    ClearColor {
        load: AttachmentLoad,
        color: Option<[f32; 4]>,
    },
    #[error("the cleared rectangle {0:?} is empty or reaches outside the render area")]
    ClearRect(vk::Rect2D),
    #[error("the operation needs a bound pipeline, but the render pass has not bound one yet")]
    WithoutPipeline,
    #[error("the pipeline draws into {pipeline:?}, but the render pass into {pass:?}")]
    PipelineFormat {
        pipeline: ColorFormat,
        pass: ColorFormat,
    },
    #[error("the pass binds {sets} sets, but the pipeline layout has {layouts}")]
    SetCount { sets: usize, layouts: usize },
    #[error("set {0} comes from another set layout than the pipeline layout has at that index")]
    SetLayout(usize),
    #[error("binding {binding} of set {set} was never written")]
    UnwrittenBinding { set: usize, binding: u32 },
    #[error("binding {binding} of set {set} samples the image that the framebuffer draws into")]
    SampledAttachment { set: usize, binding: u32 },
    #[error(
        "binding {binding} of set {set} samples an image in {actual:?}, but the set expects {expected:?}"
    )]
    SampledLayout {
        set: usize,
        binding: u32,
        expected: SampledLayout,
        actual: ImageState,
    },
    #[error(
        "binding {binding} of set {set} samples an image that an earlier command writes without a barrier before the pass"
    )]
    SampledWrite { set: usize, binding: u32 },
    #[error(
        "the draw needs the sets of the pipeline layout, but the pass has not bound them since it bound the pipeline"
    )]
    SetsUnbound,
    #[error("the pipeline layout lacks a push constant range for {0:?}")]
    PushConstantStage(ShaderStage),
    #[error("the push constant range has {expected} bytes, but the pass pushes {actual}")]
    PushConstantLength { expected: NonZeroU32, actual: usize },
    #[error(
        "the draw needs push constants for {0:?}, but the pass has not pushed them since it bound the pipeline"
    )]
    PushConstantsMissing(ShaderStages),
}

pub struct RenderPass {
    device: Arc<Device>,
    handle: vk::RenderPass,
    attachment: ColorAttachment,
}

pub struct Framebuffer {
    handle: vk::Framebuffer,
    extent: vk::Extent2D,
    viewport: vk::Viewport,
    render_pass: Arc<RenderPass>,
    view: Arc<ImageView>,
}

impl AttachmentLoad {
    const fn operation(self) -> vk::AttachmentLoadOp {
        match self {
            Self::Clear => vk::AttachmentLoadOp::CLEAR,
            Self::Load => vk::AttachmentLoadOp::LOAD,
            Self::DontCare => vk::AttachmentLoadOp::DONT_CARE,
        }
    }

    pub(crate) fn clear_values(
        self,
        color: Option<[f32; 4]>,
    ) -> Result<Vec<vk::ClearValue>, PassError> {
        match (self, color) {
            (Self::Clear, Some(float32)) => Ok(vec![vk::ClearValue {
                color: vk::ClearColorValue { float32 },
            }]),
            (Self::Load | Self::DontCare, None) => Ok(Vec::new()),
            (load, color) => Err(PassError::ClearColor { load, color }),
        }
    }
}

impl AttachmentLayout {
    pub(crate) const fn layout(self) -> vk::ImageLayout {
        match self {
            Self::ColorAttachment => vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
            Self::ShaderReadOnly => vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            Self::TransferSource => vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            Self::General => vk::ImageLayout::GENERAL,
        }
    }
}

impl RenderPass {
    pub fn new(device: &Arc<Device>, attachment: ColorAttachment) -> Result<Arc<Self>, Error> {
        let format = attachment.format;
        if !device.physical_device().renders_into(format) {
            return Err(PassError::AttachmentFormat(format).into());
        }
        let description = vk::AttachmentDescription::default()
            .format(format.format())
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(attachment.load.operation())
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .final_layout(attachment.final_layout.layout());
        let color = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color);
        let output = vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT;
        let attachment_access =
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE;
        let any_access = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
        let dependencies = [
            vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::ALL_COMMANDS)
                .dst_stage_mask(output)
                .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                .dst_access_mask(attachment_access),
            vk::SubpassDependency::default()
                .src_subpass(0)
                .dst_subpass(vk::SUBPASS_EXTERNAL)
                .src_stage_mask(output)
                .dst_stage_mask(vk::PipelineStageFlags::ALL_COMMANDS)
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(any_access),
        ];
        let info = vk::RenderPassCreateInfo::default()
            .attachments(std::slice::from_ref(&description))
            .subpasses(std::slice::from_ref(&subpass))
            .dependencies(&dependencies);
        // SAFETY: ash 0.38 offers vkCreateRenderPass only as an unsafe function. The device exists as long as its
        // `Arc`. The one attachment has a format that the device renders into, and it starts and ends in layouts that
        // an image can be in. The one subpass writes it as a color attachment. Every array that `info` points to exists
        // through the call.
        let handle =
            unsafe { device.ash().create_render_pass(&info, None) }.map_err(PassError::Create)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            attachment,
        }))
    }

    #[must_use]
    pub fn handle(&self) -> vk::RenderPass {
        self.handle
    }

    #[must_use]
    pub fn attachment(&self) -> ColorAttachment {
        self.attachment
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }
}

impl Drop for RenderPass {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyRenderPass only as an unsafe function. The render pass belongs to the
        // device. Framebuffers, pipelines and recordings that use it have an `Arc` of it.
        unsafe { self.device.ash().destroy_render_pass(self.handle, None) };
    }
}

pub struct RenderTargetFramebuffer(Arc<Framebuffer>);

impl RenderTargetFramebuffer {
    pub fn new(render_pass: &Arc<RenderPass>, target: &RenderTarget) -> Result<Self, Error> {
        let view = ImageView::new(target.image())?;
        Framebuffer::new(render_pass, &view).map(Self)
    }

    #[must_use]
    pub fn draws_into(&self, target: &RenderTarget) -> bool {
        Arc::ptr_eq(self.0.view.image(), target.image())
    }

    pub(crate) const fn framebuffer(&self) -> &Arc<Framebuffer> {
        &self.0
    }
}

impl Framebuffer {
    pub fn new(render_pass: &Arc<RenderPass>, view: &Arc<ImageView>) -> Result<Arc<Self>, Error> {
        let image = view.image();
        let device = render_pass.device();
        device.require_same_device(image.device())?;
        let pass = render_pass.attachment.format;
        if pass.format() != view.format() {
            let view = view.format();
            return Err(PassError::ViewFormat { pass, view }.into());
        }
        image.require_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)?;
        let extent = image.extent();
        let length = |length: u32| u16::try_from(length).map(f32::from);
        let viewport = vk::Viewport::default()
            .width(length(extent.width).map_err(PassError::FramebufferExtent)?)
            .height(length(extent.height).map_err(PassError::FramebufferExtent)?)
            .max_depth(1.0);
        let views = [view.handle()];
        let info = vk::FramebufferCreateInfo::default()
            .render_pass(render_pass.handle())
            .attachments(&views)
            .width(extent.width)
            .height(extent.height)
            .layers(1);
        // SAFETY: ash 0.38 offers vkCreateFramebuffer only as an unsafe function. The render pass and the view belong
        // to the device. The view has the format of the one attachment of the pass, its image has the color attachment
        // usage, and the framebuffer has the extent of that image.
        let handle = unsafe { device.ash().create_framebuffer(&info, None) }
            .map_err(PassError::CreateFramebuffer)?;
        Ok(Arc::new(Self {
            handle,
            extent,
            viewport,
            render_pass: render_pass.clone(),
            view: view.clone(),
        }))
    }

    #[must_use]
    pub fn handle(&self) -> vk::Framebuffer {
        self.handle
    }

    pub fn extent(&self) -> vk::Extent2D {
        self.extent
    }

    #[must_use]
    pub fn view(&self) -> &Arc<ImageView> {
        &self.view
    }

    #[must_use]
    pub fn render_pass(&self) -> &Arc<RenderPass> {
        &self.render_pass
    }

    pub(crate) fn viewport(&self) -> vk::Viewport {
        self.viewport
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyFramebuffer only as an unsafe function. The framebuffer belongs to the
        // device of its render pass. Recordings that use it have an `Arc` of it.
        unsafe {
            (self.render_pass.device().ash()).destroy_framebuffer(self.handle, None);
        };
    }
}

impl NamesNextStep for PassError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Create(result) | Self::CreateFramebuffer(result) => next_step_after(*result),
            Self::AttachmentFormat(_) => NextStep::UpdateGraphicsDriver,
            Self::ViewFormat { .. }
            | Self::FramebufferExtent(_)
            | Self::RenderArea(_)
            | Self::Scissor(_)
            | Self::ClearColor { .. }
            | Self::ClearRect(_)
            | Self::WithoutPipeline
            | Self::PipelineFormat { .. }
            | Self::SetCount { .. }
            | Self::SetLayout(_)
            | Self::UnwrittenBinding { .. }
            | Self::SampledAttachment { .. }
            | Self::SampledLayout { .. }
            | Self::SampledWrite { .. }
            | Self::SetsUnbound
            | Self::PushConstantStage(_)
            | Self::PushConstantLength { .. }
            | Self::PushConstantsMissing(_) => NextStep::ReportTheFailure,
        }
    }
}
