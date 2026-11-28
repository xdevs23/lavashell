// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{CountedValue, VulkanDrawError};
use crate::records::{GradientStopRecord, words_of};
use crate::shader_codes::{
    BrushKind, GradientGeometry, LayerTint, ShaderCode, ShapeKind, SpaceCoordinates,
};
use lavashell_draw::{
    ACHROMATIC_CHROMA, BlendMode, BlurEdgeMode, BlurPyramidPlan, ColorPrimaries, FillRule,
    GradientExtend, HuePath, LINEAR_SRGB_FROM_OKLAB_LMS, OKLAB_LMS_ROOTS_FROM_OKLAB, REC2020_LUMA,
    ShadowInterior, SweepDirection, UNPREMULTIPLIED_ALPHA_FLOOR, narrow_f64_to_f32,
};
use std::fmt;

enum ConstantValue {
    Code(u32),
    Float(f32),
    Vector(Vec<f32>),
    Rows(Vec<Vec<f32>>),
}

struct WgslConstant {
    name: String,
    value: ConstantValue,
}

struct Floats<'values>(&'values [f32]);

impl fmt::Display for Floats<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "vec{}<f32>(", self.0.len())?;
        for (at, value) in self.0.iter().enumerate() {
            let separator = if at == 0 { "" } else { ", " };
            write!(formatter, "{separator}{value:?}f")?;
        }
        write!(formatter, ")")
    }
}

impl fmt::Display for WgslConstant {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = &self.name;
        match &self.value {
            ConstantValue::Code(code) => writeln!(formatter, "const {name}: u32 = {code}u;"),
            ConstantValue::Float(value) => writeln!(formatter, "const {name}: f32 = {value:?}f;"),
            ConstantValue::Vector(values) => {
                let length = values.len();
                writeln!(
                    formatter,
                    "const {name}: vec{length}<f32> = {};",
                    Floats(values)
                )
            }
            ConstantValue::Rows(rows) => {
                let columns = rows.first().map_or(0, Vec::len);
                let kind = format!("array<vec{columns}<f32>, {}>", rows.len());
                write!(formatter, "const {name}: {kind} = {kind}(")?;
                for (at, row) in rows.iter().enumerate() {
                    let separator = if at == 0 { "" } else { ", " };
                    write!(formatter, "{separator}{}", Floats(row))?;
                }
                writeln!(formatter, ");")
            }
        }
    }
}

fn screaming_snake(name: &str) -> String {
    let mut screaming = String::new();
    for (at, character) in name.chars().enumerate() {
        if at > 0 && character.is_uppercase() {
            screaming.push('_');
        }
        screaming.push(character.to_ascii_uppercase());
    }
    screaming
}

fn codes<Code: ShaderCode>() -> impl Iterator<Item = WgslConstant> {
    Code::VALUES.iter().map(|value| WgslConstant {
        name: format!(
            "{}_{}",
            Code::PREFIX,
            screaming_snake(&format!("{value:?}"))
        ),
        value: ConstantValue::Code(value.code()),
    })
}

fn narrowed_one(name: &'static str, value: f64) -> Result<f32, VulkanDrawError> {
    narrow_f64_to_f32(value).map_err(|source| VulkanDrawError::ShaderConstant { name, source })
}

fn narrowed(name: &'static str, values: &[f64]) -> Result<Vec<f32>, VulkanDrawError> {
    (values.iter())
        .map(|value| narrowed_one(name, *value))
        .collect()
}

fn float(name: &'static str, value: f64) -> Result<WgslConstant, VulkanDrawError> {
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Float(narrowed_one(name, value)?),
    })
}

fn rows<const COLUMNS: usize>(
    name: &'static str,
    rows: &[[f64; COLUMNS]],
) -> Result<WgslConstant, VulkanDrawError> {
    let rows = (rows.iter())
        .map(|row| narrowed(name, row))
        .collect::<Result<_, _>>()?;
    Ok(WgslConstant {
        name: name.to_owned(),
        value: ConstantValue::Rows(rows),
    })
}

pub(crate) fn wgsl_prelude() -> Result<String, VulkanDrawError> {
    let stop_size = u32::try_from(words_of::<GradientStopRecord>())
        .map_err(VulkanDrawError::range(CountedValue::FrameDataWords))?;
    let downsample_taps =
        BlurPyramidPlan::downsample_taps().map(|(offset, weight)| [f64::from(offset), weight]);
    let constants = (codes::<ShapeKind>())
        .chain(codes::<BrushKind>())
        .chain(codes::<GradientGeometry>())
        .chain(codes::<SpaceCoordinates>())
        .chain(codes::<LayerTint>())
        .chain(codes::<HuePath>())
        .chain(codes::<GradientExtend>())
        .chain(codes::<SweepDirection>())
        .chain(codes::<FillRule>())
        .chain(codes::<ShadowInterior>())
        .chain(codes::<BlurEdgeMode>())
        .chain(codes::<BlendMode>())
        .chain([
            WgslConstant {
                name: "STOP_SIZE".to_owned(),
                value: ConstantValue::Code(stop_size),
            },
            WgslConstant {
                name: "REC2020_LUMA".to_owned(),
                value: ConstantValue::Vector(narrowed("REC2020_LUMA", &REC2020_LUMA)?),
            },
            float("ACHROMATIC_CHROMA", ACHROMATIC_CHROMA)?,
            float("UNPREMULTIPLIED_ALPHA_FLOOR", UNPREMULTIPLIED_ALPHA_FLOOR)?,
            float(
                "UPSAMPLE_NEAR_WEIGHT",
                BlurPyramidPlan::upsample_near_weight(),
            )?,
            rows("DOWNSAMPLE_TAPS", &downsample_taps)?,
            rows(
                "REC2020_FROM_SRGB",
                &ColorPrimaries::Srgb
                    .to_primaries(ColorPrimaries::Rec2020)
                    .rows(),
            )?,
            rows("OKLAB_LMS_ROOTS_FROM_OKLAB", &OKLAB_LMS_ROOTS_FROM_OKLAB)?,
            rows("LINEAR_SRGB_FROM_OKLAB_LMS", &LINEAR_SRGB_FROM_OKLAB_LMS)?,
        ]);
    Ok(constants.map(|constant| constant.to_string()).collect())
}
