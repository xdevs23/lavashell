// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    DeviceFeature, JsException, PipelineLayout, ShaderModule, TextureFormat, WebGpuDevice,
    WebGpuError,
};
use js_sys::JsNullable;
use lavashell_enum_values::FlagSet;
use send_wrapper::SendWrapper;
use web_sys::{
    GpuBlendComponent, GpuBlendFactor, GpuBlendOperation, GpuBlendState, GpuColorTargetState,
    GpuFragmentState, GpuPrimitiveState, GpuPrimitiveTopology, GpuRenderPipeline,
    GpuRenderPipelineDescriptor, GpuVertexState, gpu_color_write,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFactor {
    Zero,
    One,
    OneMinusSourceColor,
    OneMinusSourceAlpha,
    DestinationAlpha,
    OneMinusDestinationAlpha,
    SecondSourceColor,
    SecondSourceAlpha,
}

impl BlendFactor {
    fn raw(self) -> GpuBlendFactor {
        match self {
            Self::Zero => GpuBlendFactor::Zero,
            Self::One => GpuBlendFactor::One,
            Self::OneMinusSourceColor => GpuBlendFactor::OneMinusSrc,
            Self::OneMinusSourceAlpha => GpuBlendFactor::OneMinusSrcAlpha,
            Self::DestinationAlpha => GpuBlendFactor::DstAlpha,
            Self::OneMinusDestinationAlpha => GpuBlendFactor::OneMinusDstAlpha,
            Self::SecondSourceColor => GpuBlendFactor::Src1,
            Self::SecondSourceAlpha => GpuBlendFactor::Src1Alpha,
        }
    }

    fn reads_second_source(self) -> bool {
        matches!(self, Self::SecondSourceColor | Self::SecondSourceAlpha)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendOp {
    Add,
}

impl BlendOp {
    fn raw(self) -> GpuBlendOperation {
        match self {
            Self::Add => GpuBlendOperation::Add,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlendEquation {
    pub source: BlendFactor,
    pub destination: BlendFactor,
    pub op: BlendOp,
}

impl BlendEquation {
    fn raw(self) -> GpuBlendComponent {
        let component = GpuBlendComponent::new();
        component.set_src_factor(self.source.raw());
        component.set_dst_factor(self.destination.raw());
        component.set_operation(self.op.raw());
        component
    }

    fn reads_second_source(self) -> bool {
        self.source.reads_second_source() || self.destination.reads_second_source()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Blend {
    pub color: BlendEquation,
    pub alpha: BlendEquation,
}

impl Blend {
    fn raw(self) -> GpuBlendState {
        GpuBlendState::new(&self.alpha.raw(), &self.color.raw())
    }

    fn reads_second_source(self) -> bool {
        self.color.reads_second_source() || self.alpha.reads_second_source()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorTarget {
    pub format: TextureFormat,
    pub blend: Option<Blend>,
}

impl ColorTarget {
    fn require_blendable(self, device: &WebGpuDevice) -> Result<(), WebGpuError> {
        let Some(blend) = self.blend else {
            return Ok(());
        };
        if blend.reads_second_source() && !device.dual_source_blending() {
            return Err(WebGpuError::MissingDualSourceBlending);
        }
        if self.format == TextureFormat::Rgba32Float
            && !device.features().contains(DeviceFeature::Float32Blendable)
        {
            return Err(WebGpuError::BlendFormat(self.format));
        }
        Ok(())
    }

    fn raw(self) -> JsNullable<GpuColorTargetState> {
        let target = GpuColorTargetState::new(self.format.raw());
        if let Some(blend) = self.blend {
            target.set_blend(&blend.raw());
        }
        target.set_write_mask(gpu_color_write::ALL);
        JsNullable::wrap(target)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PrimitiveTopology {
    TriangleList,
    TriangleStrip,
}

impl PrimitiveTopology {
    fn raw(self) -> GpuPrimitiveTopology {
        match self {
            Self::TriangleList => GpuPrimitiveTopology::TriangleList,
            Self::TriangleStrip => GpuPrimitiveTopology::TriangleStrip,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ShaderEntry<'a> {
    pub module: &'a ShaderModule,
    pub entry_point: &'a str,
}

#[derive(Clone, Copy)]
pub struct RenderPipelineDescription<'a> {
    pub layout: &'a PipelineLayout,
    pub vertex: ShaderEntry<'a>,
    pub fragment: ShaderEntry<'a>,
    pub targets: &'a [ColorTarget],
    pub topology: PrimitiveTopology,
}

pub struct RenderPipeline {
    raw: SendWrapper<GpuRenderPipeline>,
}

impl RenderPipeline {
    pub async fn new(
        device: &WebGpuDevice,
        description: RenderPipelineDescription<'_>,
    ) -> Result<Self, WebGpuError> {
        let RenderPipelineDescription {
            layout,
            vertex,
            fragment,
            targets,
            topology,
        } = description;
        for target in targets {
            target.require_blendable(device)?;
        }
        let vertex_state = GpuVertexState::new(vertex.module.raw());
        vertex_state.set_entry_point(vertex.entry_point);
        let raw_targets: Vec<JsNullable<GpuColorTargetState>> =
            targets.iter().map(|target| target.raw()).collect();
        let fragment_state = GpuFragmentState::new(fragment.module.raw(), &raw_targets);
        fragment_state.set_entry_point(fragment.entry_point);
        let primitive = GpuPrimitiveState::new();
        primitive.set_topology(topology.raw());
        let descriptor = GpuRenderPipelineDescriptor::new(layout.raw(), &vertex_state);
        descriptor.set_fragment(&fragment_state);
        descriptor.set_primitive(&primitive);
        let raw = (device.raw().create_render_pipeline_async(&descriptor).await)
            .map_err(|thrown| WebGpuError::CreateRenderPipeline(JsException::from(thrown)))?;
        Ok(Self {
            raw: SendWrapper::new(raw),
        })
    }

    pub(crate) fn raw(&self) -> &GpuRenderPipeline {
        &self.raw
    }
}
