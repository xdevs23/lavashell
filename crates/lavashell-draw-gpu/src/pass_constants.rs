// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, GpuDrawError};
use crate::steps::BlurJob;
use lavashell_draw::{BlendMode, BlurEdgeMode, PixelExtent, PixelRange};
use lavashell_draw_shaders::records::{BlurConstants, DrawConstants};
use lavashell_draw_shaders::shader_codes::{LayerUpsample, ShaderCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlurScale {
    Half,
    Quarter,
}

impl BlurScale {
    pub(crate) const fn divisor(self) -> u32 {
        match self {
            Self::Half => 2,
            Self::Quarter => 4,
        }
    }

    pub(crate) const fn scaled_extent(self, [width, height]: [u32; 2]) -> [u32; 2] {
        let divisor = self.divisor();
        [width.div_ceil(divisor), height.div_ceil(divisor)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpsampledLayer {
    pub scale: BlurScale,
    pub edge: BlurEdgeMode,
    pub source_size: [u32; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SampledWindow {
    pub offset: [i32; 2],
    pub source_origin: [i32; 2],
    pub valid: [i32; 4],
    pub upsample: Option<UpsampledLayer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlurSourceWindow {
    pub window: SampledWindow,
    pub size: [u32; 2],
}

pub fn signed_coordinate(value: u32) -> Result<i32, GpuDrawError> {
    i32::try_from(value).map_err(GpuDrawError::range(CountedValue::PixelCoordinate))
}

pub(crate) fn valid_bounds(valid: Option<&PixelRange>) -> Result<[i32; 4], GpuDrawError> {
    valid.map_or(Ok([0; 4]), |range| {
        Ok([
            signed_coordinate(range.columns.start)?,
            signed_coordinate(range.rows.start)?,
            signed_coordinate(range.columns.end)?,
            signed_coordinate(range.rows.end)?,
        ])
    })
}

fn viewport_length(value: u32) -> Result<f32, GpuDrawError> {
    let narrowed =
        u16::try_from(value).map_err(GpuDrawError::range(CountedValue::PixelCoordinate))?;
    Ok(f32::from(narrowed))
}

pub fn draw_constants(
    extent: PixelExtent,
    mode: BlendMode,
    layer: Option<SampledWindow>,
) -> Result<DrawConstants, GpuDrawError> {
    let SampledWindow {
        offset,
        source_origin,
        valid: [min_x, min_y, max_x, max_y],
        upsample,
    } = layer.unwrap_or_default();
    let (layer_upsample, layer_source_size) = match upsample {
        None => (LayerUpsample::None, [0, 0]),
        Some(UpsampledLayer {
            scale,
            edge,
            source_size,
        }) => {
            let mode = match (scale, edge) {
                (BlurScale::Half, BlurEdgeMode::Decal) => LayerUpsample::Decal,
                (BlurScale::Half, BlurEdgeMode::Clamp) => LayerUpsample::Clamp,
                (BlurScale::Quarter, BlurEdgeMode::Decal) => LayerUpsample::QuarterDecal,
                (BlurScale::Quarter, BlurEdgeMode::Clamp) => LayerUpsample::QuarterClamp,
            };
            (
                mode,
                [
                    signed_coordinate(source_size[0])?,
                    signed_coordinate(source_size[1])?,
                ],
            )
        }
    };
    Ok(DrawConstants {
        viewport: [
            viewport_length(extent.width())?,
            viewport_length(extent.height())?,
        ],
        blend: mode.code(),
        layer_upsample: layer_upsample.code(),
        layer_offset: offset,
        layer_valid_min: [min_x, min_y],
        layer_valid_max: [max_x, max_y],
        layer_source_size,
        layer_source_origin: source_origin,
        size_alignment: [0; 2],
    })
}

impl BlurJob {
    pub fn constants(
        &self,
        source: BlurSourceWindow,
        destination_offset: [i32; 2],
    ) -> Result<BlurConstants, GpuDrawError> {
        let [min_x, min_y, max_x, max_y] = source.window.valid;
        Ok(BlurConstants {
            source_offset: source.window.offset,
            source_size: [
                signed_coordinate(source.size[0])?,
                signed_coordinate(source.size[1])?,
            ],
            valid_min: [min_x, min_y],
            valid_max: [max_x, max_y],
            destination_offset,
            edge: self.edge.code(),
            first_weight: self.kernel_at,
            radius: self.radius,
            size_alignment: 0,
            tail_alignment: [0; 2],
        })
    }

    pub fn first_source(&self, valid: [i32; 4]) -> Result<BlurSourceWindow, GpuDrawError> {
        Ok(BlurSourceWindow {
            window: SampledWindow {
                offset: [
                    signed_coordinate(self.read.columns.start)?,
                    signed_coordinate(self.read.rows.start)?,
                ],
                source_origin: [0, 0],
                valid,
                upsample: None,
            },
            size: self.read_size(),
        })
    }
}

impl BlurSourceWindow {
    pub fn written_at(
        size: [u32; 2],
        origin: [i32; 2],
        written: &PixelRange,
    ) -> Result<Self, GpuDrawError> {
        Ok(Self {
            window: SampledWindow {
                offset: origin,
                source_origin: [0, 0],
                valid: valid_bounds(Some(written))?,
                upsample: None,
            },
            size,
        })
    }
}
